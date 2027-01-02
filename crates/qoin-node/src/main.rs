use qoin_consensus::{mainnet_id, parse_hash, phased, qtst, Block, Payment, State, EMPTY};
use qoin_p2p::{read, send, setup};
use qoin_pow::Worker;
use qoin_primitives::{monetary::display, tape_b::record, Hash};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
mod index;
mod peers;
mod store;
use index::Index;
use store::{Record, Store};
type R<T> = Result<T, Box<dyn std::error::Error>>;
struct Entry {
    height: u64,
    prev: Hash,
    /// When this node admitted the block; paces QTST rewards.
    admitted: u64,
    /// Only kept here by a chain without a store. Otherwise read it from disk.
    block: Option<Block>,
    /// Dropped for old blocks; see `Index::keep`.
    state: Option<State>,
    tape: Hash,
}
/// A block on the best chain, as requests see it.
struct View {
    block: Block,
    tape: Hash,
}
/// Where a block came from decides which local admission checks it meets.
enum From {
    /// This node's own mining round, paced by its clock.
    Mined,
    /// Someone else's block. Its header time must not be ahead of this clock.
    Relayed,
    /// This node's store: the recorded time, and the tape if verified before.
    Stored(u64, Option<Hash>),
}
struct Round {
    started: Instant,
    block: Block,
}
struct Chain {
    pending: qoin_consensus::Queue<qoin_consensus::Share>,
    /// Verifier proofs for the current parent (OM-REHEARSAL).
    verifiers: qoin_consensus::Queue<qoin_consensus::Verify>,
    /// OM-REHEARSAL: proofs from the search the tip just closed, for the next block.
    ready: (Hash, qoin_consensus::Queue<qoin_consensus::Share>, qoin_consensus::Queue<qoin_consensus::Verify>),
    /// (parent id, digest of the parent's sine), so a verify request costs one RandomX hash.
    sine: Option<(Hash, Hash)>,
    round: Option<Round>,
    store: Option<Store>,
    initial: State,
    tip: Hash,
    entries: BTreeMap<Hash, Entry>,
    index: Index,
    worker: Worker,
}
fn now() -> R<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
impl Chain {
    /// Empty chain on `net`. Without a store nothing is written to disk.
    fn new(net: Hash, store: Option<Store>) -> Self {
        Chain {
            pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None, round: None,
            store, initial: State::new(net), tip: net, entries: BTreeMap::new(), index: Index::default(), worker: Worker::default(),
        }
    }
    /// Earliest time this node may pay itself for a child of `parent` on QTST.
    /// Local policy only, on top of the 300-second header rule every node checks.
    fn due(&self, parent: &Hash) -> R<u64> {
        if self.initial.net != qtst() || *parent == self.initial.net {
            return Ok(0);
        }
        let admitted = self.entries.get(parent).ok_or("unknown parent")?.admitted;
        Ok(admitted.checked_add(300).ok_or("time overflow")?)
    }
    fn block(&self, id: &Hash) -> R<Block> {
        let e = self.entries.get(id).ok_or("unknown block")?;
        match (&e.block, &self.store) {
            (Some(b), _) => Ok(b.clone()),
            (None, Some(s)) => Ok(s.get(e.height, id)?.block),
            (None, None) => Err("block not kept".into()),
        }
    }
    /// Read every stored block, parents first, then any block files an older
    /// node left in `dir`. Nothing is trusted that fails a check.
    fn load(&mut self, dir: &std::path::Path) -> R<()> {
        let Some(store) = &self.store else { return Ok(()) };
        let trusted = store.trusted;
        for (height, id) in store.keys()? {
            let r = self.store.as_ref().expect("checked").get(height, &id)?;
            self.ingest_from(r.block, From::Stored(r.admitted, trusted.then_some(r.tape)), 0)?;
        }
        self.store.as_mut().expect("checked").trust()?;
        for b in store::old_files(dir)? {
            if !self.entries.contains_key(&b.h.block_id()) {
                // The header time stands in for the clock: these were admitted long ago.
                let time = b.h.timestamp;
                self.ingest_from(b, From::Relayed, time)?;
            }
        }
        Ok(())
    }

    fn state(&self) -> &State {
        self.entries
            .get(&self.tip)
            .map_or(&self.initial, |e| e.state.as_ref().expect("the tip keeps its state"))
    }
    fn ingest(&mut self, b: Block, from: From) -> R<String> {
        self.ingest_from(b, from, now()?)
    }
    fn ingest_from(&mut self, b: Block, from: From, clock: u64) -> R<String> {
        let id = b.h.block_id();
        if self.entries.contains_key(&id) {
            return Err("duplicate block".into());
        }
        // Future-timestamp checks are admission policy for new blocks only, and
        // use this node's own clock. Reloading saved blocks must work even with a
        // wrong clock (see restart_needs_no_clock_and_refuses_damage).
        if !matches!(from, From::Stored(..)) {
            qoin_consensus::check_clock(b.h.timestamp, clock, qoin_consensus::max_future_drift(self.initial.net))?;
        }
        let (parent, prev) = if b.h.prev_block_id == self.initial.net {
            (&self.initial, EMPTY)
        } else {
            let e = self
                .entries
                .get(&b.h.prev_block_id)
                .ok_or("unknown parent")?;
            let state = e.state.as_ref().ok_or("this branch leaves the chain too far back; add it from a configured peer")?;
            (state, e.tape)
        };
        // Verified by an earlier run of this node, byte for byte.
        let known = if let From::Stored(_, tape) = from { tape } else { None };
        let state = match known {
            Some(_) => parent.replay(&b)?,
            None => parent.verify(&b, &mut self.worker)?,
        };
        let admitted = match from {
            From::Mined if clock < self.due(&b.h.prev_block_id)? => return Err("QTST reward clock locked".into()),
            From::Mined => clock,
            From::Relayed => b.h.timestamp,
            From::Stored(time, _) => time,
        };
        let tape = known.unwrap_or_else(|| record(&b.wave_seed(), &prev).1);
        // On disk first, memory second.
        let mut kept = None;
        let b = match &self.store {
            Some(store) if !matches!(from, From::Stored(..)) => {
                let r = Record { block: b, tape, admitted };
                store.put(&id, &r)?;
                r.block
            }
            Some(_) => b,
            None => {
                kept = Some(b.clone());
                b
            }
        };

        let wins = state.chainwork > self.state().chainwork
            || (state.chainwork == self.state().chainwork && id < self.tip);
        let line = format!(
            "accepted height={} block={} cb={} payout={} tape_b={} tx={} issued={} best={}",
            b.h.height,
            hex::encode(id),
            hex::encode(if qoin_consensus::shared_network(state.net) { b.reward_id(b.miner) } else { b.coinbase(&state.net) }),
            display(b.payout),
            hex::encode(tape),
            b.tx.as_ref()
                .map_or("-".into(), |t| hex::encode(t.id(&state.net))),
            display(state.issued),
            wins
        );
        if wins {
            let (shares, verifiers) = (std::mem::take(&mut self.pending), std::mem::take(&mut self.verifiers));
            let closed = b.h.prev_block_id;
            if closed == self.tip {
                self.ready = (closed, shares, verifiers);
            } else if closed != self.ready.0 {
                self.ready = Default::default();
            }
            self.tip = id
        }
        self.entries.insert(
            id,
            Entry {
                height: b.h.height,
                prev: b.h.prev_block_id,
                admitted,
                block: kept,
                state: Some(state),
                tape,
            },
        );
        self.keep_state(id);
        if wins {
            self.follow_tip();
        }
        Ok(line)
    }
    /// Remember that `id` has its state in memory, and drop the oldest others.
    fn keep_state(&mut self, id: Hash) {
        self.index.kept.push_back(id);
        while self.index.kept.len() > self.index.keep {
            let old = self.index.kept.pop_front().expect("not empty");
            if old == self.tip {
                self.index.kept.push_back(old);
            } else if let Some(e) = self.entries.get_mut(&old) {
                e.state = None;
            }
        }
    }
    /// Bring the by-height list in line with a new tip.
    fn follow_tip(&mut self) {
        let (mut path, mut id) = (Vec::new(), self.tip);
        while let Some(e) = self.entries.get(&id) {
            let height = e.height as usize;
            if self.index.best.get(height) == Some(&id) {
                break;
            }
            path.push(id);
            id = e.prev;
        }
        self.index.best.truncate(self.entries.get(&id).map_or(0, |e| e.height as usize + 1));
        self.index.best.extend(path.into_iter().rev());
    }
    /// Work out an old block's state again from the last one still in memory, or
    /// from the start. These blocks were verified when they were added.
    fn restore(&mut self, id: Hash) -> R<()> {
        let (mut path, mut at) = (Vec::new(), id);
        let mut state = loop {
            match self.entries.get(&at) {
                None if at == self.initial.net => break self.initial.clone(),
                None => return Err("unknown parent".into()),
                Some(Entry { state: Some(s), .. }) => break s.clone(),
                Some(e) => {
                    path.push(at);
                    at = e.prev;
                }
            }
        };
        if path.is_empty() {
            return Ok(());
        }
        for step in path.iter().rev() {
            state = state.replay(&self.block(step)?)?;
        }
        self.entries.get_mut(&id).expect("found above").state = Some(state);
        self.keep_state(id);
        Ok(())
    }
    fn at(&self, height: u64) -> R<View> {
        if self.index.best.is_empty() {
            return Err("empty".into());
        }
        let id = usize::try_from(height).ok().and_then(|h| self.index.best.get(h)).ok_or("unknown height")?;
        Ok(View { block: self.block(id)?, tape: self.entries[id].tape })
    }
    fn request(&mut self, line: &str) -> R<String> {
        let s = self.state();
        let args: Vec<_> = line.split_ascii_whitespace().collect();
        match args.as_slice() {
            ["share-job"] if qoin_consensus::shared_network(s.net) => {
                Ok(format!("{} {} {}", hex::encode(s.parent), s.next, s.bits()?))
            }
            ["share", parent, owner, nonce, rest @ ..] if qoin_consensus::shared_network(s.net) && rest.len() <= 1 => {
                let tone = tone_arg(rest.first().copied())?;
                let share = qoin_consensus::Share {owner: parse_hash(owner)?, nonce: nonce.parse()?, tone};
                let (net, open, closed) = (s.net, s.open_job()?, s.proof_job()?);
                // A proof that arrives just after its round closed still counts for the next block.
                let (job, queue) = match (parse_hash(parent)?, closed) {
                    (p, _) if p == open.parent => (open, &mut self.pending),
                    (p, Some(j)) if p == j.parent => { self.ready.0 = p; (j, &mut self.ready.1) }
                    _ => return Err("stale share".into()),
                };
                if queue.contains(&share) { return Err("duplicate share".into()); }
                let draw = share.draw_on(net, job.parent, job.height, job.bits, &mut self.worker)?.ok_or("invalid share")?;
                if !queue.offer(share, draw, qoin_consensus::rewards::MAX_SHARES) {
                    return Ok("valid, but this block's places hold better draws".into());
                }
                Ok("counted for an upcoming block".into())
            }
            ["verify-job"] if qoin_consensus::fair_network(s.net) => {
                let (parent, next, bits) = (s.parent, s.next, s.bits()?);
                let sine = match self.sine { Some((p, d)) if p == parent => d, _ => s.parent_sine() };
                self.sine = Some((parent, sine));
                Ok(format!("{} {} {} {}", hex::encode(parent), next, bits, hex::encode(sine)))
            }
            ["verify", parent, owner, nonce] if qoin_consensus::fair_network(s.net) => {
                let v = qoin_consensus::Verify { owner: parse_hash(owner)?, nonce: nonce.parse()? };
                let (net, open, closed) = (s.net, s.open_job()?, s.proof_job()?);
                let (job, queue) = match (parse_hash(parent)?, closed) {
                    (p, _) if p == open.parent => (open, &mut self.verifiers),
                    (p, Some(j)) if p == j.parent => { self.ready.0 = p; (j, &mut self.ready.2) }
                    _ => return Err("stale verifier proof".into()),
                };
                if queue.contains(&v) { return Err("duplicate verifier proof".into()); }
                if job.wave == EMPTY { return Err("no parent sine to verify".into()); }
                let sine = match self.sine {
                    Some((p, d)) if p == job.parent => d,
                    _ => qoin_consensus::sine_digest(&job.wave),
                };
                self.sine = Some((job.parent, sine));
                let draw = v.draw_on(net, job.parent, sine, job.height, job.bits, &mut self.worker)?.ok_or("invalid verifier proof")?;
                if !queue.offer(v, draw, qoin_consensus::rewards::MAX_VERIFIERS) {
                    return Ok("valid, but this block's places hold better draws".into());
                }
                Ok("counted for an upcoming block".into())
            }
            // Proofs waiting here, as commands a peer can check and add to its own node.
            ["pool"] if qoin_consensus::fair_network(s.net) => {
                let mut lines = vec!["POOL".to_owned()];
                for (parent, shares, verifiers) in [(s.parent, &self.pending, &self.verifiers), (self.ready.0, &self.ready.1, &self.ready.2)] {
                    let p = hex::encode(parent);
                    lines.extend(shares.list().iter().map(|x| format!("share {p} {} {} {}", hex::encode(x.owner), x.nonce, x.tone)));
                    lines.extend(verifiers.list().iter().map(|x| format!("verify {p} {} {}", hex::encode(x.owner), x.nonce)));
                }
                Ok(lines.join("\n"))
            }
            ["reveal", height] if phased(s.net) => {
                Ok(format!("{:016X}",self.at(height.parse()?)?.block.reveal()))
            }
            ["check-signature", owner, tx] if s.net == mainnet_id() => {
                let t = Payment::parse(&hex::decode(tx)?)?;
                if t.anchor != Some(s.parent) {
                    return Err("wrong tip".into());
                }
                t.verify_spend_signature(&s.net, parse_hash(owner)?)?;
                Ok("signature valid only; no funds checked or transferred".into())
            }
            ["status"] => Ok(format!(
                "{} {} {} {} {} {} {}",
                if s.net == qoin_consensus::om_id() {
                    "OM-SHARED"
                } else if s.net == qoin_consensus::rehearsal_id() {
                    "OM-REHEARSAL"
                } else if qoin_consensus::genesis_network(s.net) {
                    "GENESIS-TEST"
                } else if s.net == mainnet_id() {
                    "QOIN-RC"
                } else if s.net == qtst() {
                    "QTST"
                } else {
                    "QDEV"
                },
                hex::encode(s.net),
                s.next,
                hex::encode(self.tip),
                display(s.issued),
                s.chainwork,
                self.entries.len()
            )),
            // Coins issued but held by the chain until two of the three payout keys agree.
            ["reserves"] if qoin_consensus::fair_network(s.net) => {
                Ok(format!("training={} audit={}", display(s.training), display(s.audit)))
            }
            // Held coins, the next payout number, standing approvals and every payout made.
            ["payouts"] if qoin_consensus::fair_network(s.net) => {
                let mut lines = Vec::new();
                for part in qoin_consensus::payout::Part::ALL {
                    lines.push(format!("{} held={} next={}", part.name(), display(s.held(part)), s.payouts.serial(part)));
                }
                for (part, signer, a) in s.payouts.standing(s.next) {
                    lines.push(format!("approval {} by={} to={} amount={} height={}", part.name(), hex::encode(signer), hex::encode(a.recipient), display(a.amount), a.height));
                }
                // The newest 100; older ones stay in the blocks.
                // serial= and atoms= let a reward sheet check its earlier lines.
                let mut serials = std::collections::BTreeMap::new();
                let numbered: Vec<_> = s.payouts.paid.iter().map(|p| {
                    let n = serials.entry(p.part).or_insert(0u64);
                    *n += 1;
                    (*n - 1, p)
                }).collect();
                for (serial, p) in numbered.iter().rev().take(100) {
                    lines.push(format!("paid {} to={} amount={} height={} serial={serial} atoms={}", p.part.name(), hex::encode(p.recipient), display(p.amount), p.height, p.amount));
                }
                Ok(lines.join("\n"))
            }
            ["resolve", name] => {
                qoin_consensus::name_code(name)?;
                Ok(hex::encode(
                    s.names.get(*name).ok_or("name not registered")?,
                ))
            }
            ["lesson", pack] => {
                let l = s.lessons.get(&parse_hash(pack)?).ok_or("lesson pack not recorded")?;
                Ok(format!("signer={} height={}", hex::encode(l.signer), l.height))
            }
            ["handle", owner] => {
                let id = parse_hash(owner)?;
                Ok(s.names
                    .iter()
                    .find(|(_, v)| **v == id)
                    .map_or_else(|| "-".into(), |(k, _)| k.clone()))
            }
            ["balance", owner] => {
                let owner = parse_hash(owner)?;
                let (mut free, mut immature) = (0, 0);
                for c in s.coins.values().filter(|c| c.owner == owner) {
                    if c.unlock <= s.next {
                        free += c.value
                    } else {
                        immature += c.value
                    }
                }
                Ok(format!(
                    "available={} immature={}",
                    display(free),
                    display(immature)
                ))
            }
            ["coins", owner] => {
                let owner = parse_hash(owner)?;
                let mut coins: Vec<_> = s.coins.iter().filter(|(_, c)| c.owner == owner).collect();
                // A reply holds 64 KiB. Past that, list what is most useful to
                // spend: unlocked coins first, largest first.
                if coins.len() > MAX_COINS {
                    coins.sort_by_key(|(_, c)| (c.unlock > s.next, std::cmp::Reverse(c.value)));
                    coins.truncate(MAX_COINS);
                }
                let mut rows = String::from("UTXO");
                for (id, c) in coins {
                    rows.push_str(&format!("\n{} {} {}", hex::encode(id), c.value, c.unlock))
                }
                Ok(rows)
            }
            ["qlc", n] if phased(s.net) => {
                let b = &self.at(n.parse()?)?.block;
                Ok(hex::encode(qoin_primitives::om::recipe(b.h.height, b.wave_seed())))
            }
            ["get", n] => Ok(hex::encode(self.at(n.parse()?)?.block.bytes())),
            ["tape", n] => Ok(hex::encode(self.at(n.parse()?)?.tape)),
            ["wait"] => Ok("0".to_owned()),
            ["template", miner, payment, rest @ ..] if rest.len() <= 1 => {
                let raw = if *payment == "-" { vec![] } else { hex::decode(payment)? };
                let strict = phased(s.net);
                let ts = now()?
                    .checked_add(if strict { 300 } else { 0 })
                    .ok_or("clock")?;
                let mut b = if raw.is_empty() {
                    s.template(parse_hash(miner)?, None, ts)?
                } else if raw.starts_with(&qoin_consensus::recovery::SLH192.to_be_bytes()) {
                    s.template_recovery(parse_hash(miner)?, qoin_consensus::recovery::Recovery::parse(&raw)?, ts)?
                } else {
                    s.template(parse_hash(miner)?, Some(Payment::parse(&raw)?), ts)?
                };
                if qoin_consensus::shared_network(s.net) {
                    let closed = qoin_consensus::fair_network(s.net);
                    b.include_shares(if closed { self.ready.1.list() } else { self.pending.list() })?;
                }
                if qoin_consensus::fair_network(s.net) {
                    b.include_verifiers(self.ready.2.list())?;
                }
                if qoin_consensus::fair_network(s.net) {
                    let tone = tone_arg(rest.first().copied())?;
                    b.set_tone(if tone == qoin_consensus::NO_TONE { return Err("fair-launch templates name the winner's solfeggio (174..963 Hz)".into()) } else { tone })?;
                } else if !rest.is_empty() {
                    return Err("only fair-launch chains record a solfeggio".into());
                }
                let bytes = hex::encode(b.bytes());
                if strict {
                    self.round = Some(Round {
                        started: Instant::now(),
                        block: b,
                    });
                }
                Ok(bytes)
            }
            ["seal", seed, digest] if phased(s.net) => {
                let r = self.round.as_mut().ok_or("start Part A first")?;
                if r.block.h.prev_block_id != self.tip
                    || r.block.wave_seed() != parse_hash(seed)?
                    || r.block.salt != EMPTY
                {
                    return Err("stale Part A".into());
                }
                if r.started.elapsed().as_secs() < 150 {
                    return Err("Part A incomplete".into());
                }
                let digest = parse_hash(digest)?;
                if digest != qoin_primitives::tape_b::WaveHalf::full(r.block.wave_seed(), false) {
                    return Err("Part A waveform mismatch".into());
                }
                let mut salt = EMPTY;
                File::open("/dev/urandom")?.read_exact(&mut salt)?;
                r.block.seal(salt, digest);
                r.started = Instant::now();
                Ok(hex::encode(r.block.bytes()))
            }
            ["finish", bytes, digest] if phased(s.net) => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                let r = self.round.as_ref().ok_or("missing Part A")?;
                if r.block.salt == EMPTY || r.block.h.prev_block_id != self.tip {
                    return Err("Part A missing or stale".into());
                }
                let mut expected = r.block.clone();
                expected.h.nonce = b.h.nonce;
                if expected.bytes() != b.bytes() {
                    return Err("different challenge".into());
                }
                if r.started.elapsed().as_secs() < 150 {
                    return Err("Part B incomplete".into());
                }
                if parse_hash(digest)?
                    != qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), true)
                {
                    return Err("Part B waveform mismatch".into());
                }
                let result = self.ingest(b, From::Mined)?;
                self.round = None;
                Ok(result)
            }
            ["submit", bytes] => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                self.ingest(b, From::Relayed)
            }
            // From a peer this node chose to follow. The branch may leave our
            // chain anywhere, so an old state is worked out again if needed.
            ["follow", bytes] => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                if self.entries.contains_key(&b.h.prev_block_id) && !self.entries.contains_key(&b.h.block_id()) {
                    self.restore(b.h.prev_block_id)?;
                }
                self.ingest(b, From::Relayed)
            }
            _ => Err("unknown command".into()),
        }
    }
}
/// Rows in one `coins` reply. The longest row is 107 bytes.
const MAX_COINS: usize = 600;

fn main() -> R<()> {
    let a: Vec<_> = env::args().collect();
    if a.len() >= 3 && a[1] == "--audit-shared" {
        let mut state = State::new(qoin_consensus::om_id());
        let mut verifier = Worker::default();
        for path in &a[2..] {
            let mut raw = Vec::new();
            File::open(path)?.take(qoin_consensus::MAX_BLOCK_BYTES as u64 + 1).read_to_end(&mut raw)?;
            if raw.len() > qoin_consensus::MAX_BLOCK_BYTES { return Err("oversize OM block".into()); }
            let block = Block::parse(&raw)?;
            qoin_consensus::check_clock(block.h.timestamp, now()?, qoin_consensus::max_future_drift(state.net))?;
            state = state.verify(&block, &mut verifier)?;
            println!("height={} reveal={:016X} issued={}", block.h.height, block.reveal(), state.issued);
            for (id,coin) in &state.coins {
                if block.reward_id(coin.owner) == *id {
                    println!("{} {} atoms={} unlock={}",hex::encode(id),hex::encode(coin.owner),coin.value,coin.unlock);
                }
            }
        }
        return Ok(());
    }
    if a.len() == 2 && a[1] == "--om-qlc" {
        std::io::stdout().lock().write_all(&qoin_primitives::om::anchor_recipe())?;
        return Ok(());
    }
    if a.len() == 3 && a[1] == "--verify-om" {
        let mut raw = Vec::new();
        File::open(&a[2])?.take(50).read_to_end(&mut raw)?;
        if raw.as_slice() != qoin_primitives::om::anchor_recipe().as_slice() {
            return Err("wrong OM.QLC".into());
        }
        let state = State::new(qoin_consensus::om_id());
        println!("OM anchor {} issued={} outputs={}", hex::encode(state.parent), state.issued, state.coins.len());
        return Ok(());
    }
    if a.len() == 3 && a[1] == "--verify-om-wav" {
        if !qoin_primitives::om::verify(File::open(&a[2])?)? {
            return Err("noncanonical OM.WAV".into());
        }
        let state = State::new(qoin_consensus::om_id());
        println!("OM anchor {} issued={} outputs={}", hex::encode(state.parent), state.issued, state.coins.len());
        return Ok(());
    }
    if a.len() == 2 && a[1] == "--render-om" {
        qoin_primitives::om::render(std::io::stdout().lock())?;
        return Ok(());
    }
    if a.len() == 4 && a[1] == "--export" {
        // STORE_FOLDER OUT_FOLDER, with the node stopped: one public .blk file per block.
        if !PathBuf::from(&a[2]).join(store::FILE).is_file() {
            return Err("no block store in that folder".into());
        }
        println!("{} blocks", Store::open(&PathBuf::from(&a[2]))?.export(&PathBuf::from(&a[3]))?);
        return Ok(());
    }
    if a.len() == 2 && a[1] == "--qtst-id" {
        println!("{}", hex::encode(qtst()));
        return Ok(());
    }
    if a.len() != 4 {
        return Err("qoin-node DATA_ROOT PORT NETWORK_HEX|QTST|QOIN-RC|OM-REHEARSAL|GENESIS-TEST".into());
    }
    let net = if matches!(a[3].as_str(), "QOIN-RC" | "QOIN-RC-EMPTY") {
        mainnet_id()
    } else if a[3] == "QTST" {
        qtst()
    } else if a[3] == "OM-REHEARSAL" {
        // Private, zero-value run of the OM shared-reward rules on its own
        // network id. Loopback only, like every other mode of this node.
        qoin_consensus::rehearsal_id()
    } else if a[3] == "GENESIS-TEST" {
        let charter = qoin_consensus::load_charter()?;
        println!("charter {} tone={}Hz not-before={} invite={}-of-{}", charter.name, charter.tone_hz(),
            charter.not_before, charter.invite_threshold, charter.invite_keys.len());
        charter.network
    } else {
        parse_hash(&a[3])?
    };
    if hex::encode(net) == "697ed0accee7bee445b93e14899a0880b38792984b73baca61896a73eab2c284"
        || hex::encode(net) == "de78d243c1ca90761b54f63db1670cabdddcf0efbf08f37e2d954adec3879a27"
        || hex::encode(net) == "179d43169a648a9bf4780f2eeccc3cec082b249e23c347e35bc74f387c335a07"
    {
        return Err("retired QTST network".into());
    }
    if net == qoin_consensus::om_id() {
        return Err("OM anchor cannot be opened through the QDEV network argument".into());
    }
    if net == EMPTY {
        return Err("zero network".into());
    }
    let server = TcpListener::bind((Ipv4Addr::LOCALHOST, a[2].parse::<u16>()?))?;
    let dir = PathBuf::from(&a[1])
        .join(if net == mainnet_id() {
            "QOIN-RC"
        } else if net == qtst() {
            "QTST"
        } else if net == qoin_consensus::rehearsal_id() {
            "OM-REHEARSAL"
        } else if qoin_consensus::genesis_network(net) {
            "GENESIS-TEST"
        } else {
            "QDEV"
        })
        .join(hex::encode(net));
    fs::create_dir_all(&dir)?;
    let mut chain = Chain::new(net, Some(Store::open(&dir)?));
    chain.load(&dir)?;
    // QOIN mainnet has no pinned genesis yet, so QOIN-RC opens an empty store
    // that refuses every block 0 (the retired RC fixture included).
    println!(
        "ready {} {}",
        server.local_addr()?,
        chain.request("status")?
    );
    let (jobs, inbox) = mpsc::channel::<Job>();
    let public = env::var("QOIN_PUBLIC_ADDR").ok().filter(|s| !s.is_empty());
    let peers: Vec<String> = env::var("QOIN_PEERS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let sealed = env::var("QOIN_SEALED_ADDR").ok().filter(|s| !s.is_empty());
    let allowed = peers::keys(&env::var("QOIN_PEER_KEYS").unwrap_or_default())?;
    check_peers(net, public.is_some(), &peers, sealed.is_some() && allowed.is_empty())?;
    let me = if sealed.is_some() || peers.iter().any(|p| p.starts_with("fotr://")) {
        let path = env::var_os("QOIN_NODE_KEY").map_or_else(|| PathBuf::from(&a[1]).join("node.fotr"), PathBuf::from);
        let me = Arc::new(peers::identity(&path)?);
        println!("peer key {}", me.public().fingerprint());
        Some(me)
    } else {
        None
    };
    if let (Some(addr), Some(me)) = (sealed, &me) {
        let listener = TcpListener::bind(&addr)?;
        println!("sealed {} (read, relay and shares only)", listener.local_addr()?);
        let (me, jobs) = (me.clone(), jobs.clone());
        thread::spawn(move || peers::serve(listener, me, allowed, jobs));
    }
    if let Some(addr) = public {
        let listener = TcpListener::bind(&addr)?;
        println!("public {} (read, relay and shares only)", listener.local_addr()?);
        let jobs = jobs.clone();
        thread::spawn(move || serve_public(listener, jobs));
    }
    if !peers.is_empty() {
        let jobs = jobs.clone();
        thread::spawn(move || follow(peers, me, jobs));
    }
    {
        let jobs = jobs.clone();
        thread::spawn(move || serve_loopback(server, jobs));
    }
    drop(jobs);
    // The chain, and its RandomX worker, stay on this thread. Listeners and the
    // peer follower only pass request lines in and responses out.
    for job in inbox {
        let response = if job.public && !public_command(&job.line) {
            "ERR not available on the public port".to_owned()
        } else {
            chain.request(&job.line).unwrap_or_else(|e| format!("ERR {e}"))
        };
        if response.starts_with("accepted") || (!job.public && response.starts_with("ERR")) {
            println!("{response}")
        }
        let _ = job.reply.send(response);
    }
    Ok(())
}

struct Job {
    line: String,
    public: bool,
    reply: mpsc::Sender<String>,
}

/// A solfeggio given as Hz (174..963) or index (0..8); none means NO_TONE.
fn tone_arg(arg: Option<&str>) -> Result<u8, Box<dyn std::error::Error>> {
    let Some(a) = arg else { return Ok(qoin_consensus::NO_TONE) };
    let n: u16 = a.parse()?;
    let i = qoin_consensus::SOLFEGGIO.iter().position(|&hz| hz == n)
        .or_else(|| (usize::from(n) < 9).then_some(usize::from(n)))
        .ok_or("pick one of the nine solfeggio tones")?;
    Ok(i as u8)
}

/// Commands a stranger may send. Mining rounds (template, seal, finish) and
/// everything that touches local state other than validated relay stay on
/// the loopback port.
const PUBLIC: &[&str] = &[
    "status", "get", "tape", "balance", "coins", "resolve", "handle", "lesson", "qlc", "reveal",
    "share-job", "share", "submit", "verify-job", "verify", "pool",
    "reserves", "payouts",
];
const PUBLIC_CONNECTIONS: usize = 16;

fn public_command(line: &str) -> bool {
    line.split_ascii_whitespace()
        .next()
        .is_some_and(|c| PUBLIC.contains(&c))
}

/// Networks that may open a plain public port or follow plain peers.
fn open_network(net: Hash) -> bool {
    net != qtst() && net != mainnet_id()
}
/// QTST and the QOIN candidate only talk to peers over sealed channels with
/// keys named on both sides. Nothing falls back to a plain connection.
fn check_peers(net: Hash, public: bool, peers: &[String], sealed_to_anyone: bool) -> R<()> {
    if open_network(net) {
        return Ok(());
    }
    if public {
        return Err("this network has no plain public port; use QOIN_SEALED_ADDR".into());
    }
    if peers.iter().any(|p| !p.starts_with("fotr://")) {
        return Err("this network only follows fotr://HOST:PORT#KEY peers".into());
    }
    if sealed_to_anyone {
        return Err("name the peers you accept in QOIN_PEER_KEYS".into());
    }
    Ok(())
}

fn ask(jobs: &mpsc::Sender<Job>, line: String, public: bool) -> Option<String> {
    let (reply, answer) = mpsc::channel();
    jobs.send(Job { line, public, reply }).ok()?;
    answer.recv_timeout(Duration::from_secs(60)).ok()
}

fn answer(mut stream: TcpStream, jobs: &mpsc::Sender<Job>, public: bool) {
    if setup(&stream).is_err() {
        return;
    }
    if let Ok(line) = read(&mut stream) {
        let response = ask(jobs, line, public).unwrap_or_else(|| "ERR node busy".into());
        let _ = send(stream, &response);
    }
}

fn serve_loopback(server: TcpListener, jobs: mpsc::Sender<Job>) {
    for stream in server.incoming().flatten() {
        answer(stream, &jobs, false);
    }
}

fn serve_public(server: TcpListener, jobs: mpsc::Sender<Job>) {
    let open = Arc::new(AtomicUsize::new(0));
    for stream in server.incoming().flatten() {
        if open.fetch_add(1, Ordering::SeqCst) >= PUBLIC_CONNECTIONS {
            open.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let (jobs, open) = (jobs.clone(), open.clone());
        thread::spawn(move || {
            answer(stream, &jobs, true);
            open.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

/// Pull blocks from peers whose best chain has more work than ours. Every
/// block goes through the same validation as a local submit.
fn follow(peers: Vec<String>, me: Option<Arc<qoin_p2p::Identity>>, jobs: mpsc::Sender<Job>) {
    loop {
        for peer in &peers {
            if let Err(e) = pull(peer, me.as_deref(), &jobs) {
                println!("peer {peer}: {e}");
            }
        }
        thread::sleep(Duration::from_secs(20));
    }
}

fn pull(peer: &str, me: Option<&qoin_p2p::Identity>, jobs: &mpsc::Sender<Job>) -> Result<(), String> {
    let peer = &mut qoin_p2p::Link::open(peer, me)?;
    let ours = ask(jobs, "status".into(), false).ok_or("node busy")?;
    let theirs = peer.ask("status")?;
    let (o, t): (Vec<_>, Vec<_>) = (
        ours.split_whitespace().collect(),
        theirs.split_whitespace().collect(),
    );
    if o.len() != 7 || t.len() != 7 || o[1] != t[1] {
        return Err("different network".into());
    }
    let work = |f: &[&str]| f[5].parse::<u64>().map_err(|_| "bad status".to_string());
    if work(&t)? <= work(&o)? {
        return pull_pool(peer, jobs);
    }
    let height: u64 = t[2].parse().map_err(|_| "bad status")?;
    let mine: u64 = o[2].parse().map_err(|_| "bad status")?;
    // Start where the two chains part instead of at the first block.
    let start = qoin_p2p::fork_height(mine.min(height), |n| {
        let get = format!("get {n}");
        Ok(peer.ask(&get)? == ask(jobs, get, false).ok_or("node busy")?)
    })?;
    for n in start..height {
        let block = peer.ask(&format!("get {n}"))?;
        if block.len() > 2 * qoin_consensus::MAX_BLOCK_BYTES || !block.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("bad block from peer".into());
        }
        let result = ask(jobs, format!("follow {block}"), false).ok_or("node busy")?;
        if let Some(e) = result.strip_prefix("ERR ") {
            if e != "duplicate block" {
                return Err(format!("height {n}: {e}"));
            }
        }
    }
    pull_pool(peer, jobs)
}

/// Copy a peer's waiting proofs, so whichever node makes the next block pays
/// the listeners and icelinkers of both. Every proof is checked again here.
fn pull_pool(peer: &mut qoin_p2p::Link, jobs: &mpsc::Sender<Job>) -> Result<(), String> {
    let Ok(pool) = peer.ask("pool") else { return Ok(()) };
    let limit = 2 * (qoin_consensus::rewards::MAX_SHARES + qoin_consensus::rewards::MAX_VERIFIERS);
    for line in pool.lines().skip(1).take(limit) {
        if line.starts_with("share ") || line.starts_with("verify ") {
            ask(jobs, line.into(), true).ok_or("node busy")?;
        }
    }
    Ok(())
}


#[test]
fn shorter_harder_chain_wins() -> R<()> {
    let mut c = Chain::new(qtst(), None);
    let t = c.initial.timestamp;
    let mut parent = qtst();
    for (i, delta) in [0, 345900, 346200, 346500].into_iter().enumerate() {
        let mut b = c.state().template([7; 32], None, t + delta)?;
        b.seal(
            [7; 32],
            qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false),
        );
        while !c.worker.valid(&b.h, &qtst())? {
            b.h.nonce += 1;
        }
        if i == 0 {
            parent = b.h.block_id();
        }
        c.ingest_from(b, From::Relayed, t + 400000)?;
    }
    assert_eq!((c.state().next, c.state().chainwork), (4, 20));
    for delta in [300, 600] {
        let mut b = c.entries[&parent]
            .state.as_ref().unwrap()
            .template([8; 32], None, t + delta)?;
        b.seal(
            [7; 32],
            qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false),
        );
        while !c.worker.valid(&b.h, &qtst())? {
            b.h.nonce += 1;
        }
        parent = b.h.block_id();
        c.ingest_from(b, From::Relayed, t + 400000)?;
    }
    assert_eq!((c.state().next, c.state().chainwork), (3, 24));
    assert_eq!(c.tip, parent);
    Ok(())
}

#[test]
fn reward_spacing_and_restart() -> R<()> {
    let d = env::temp_dir().join(format!(
        "qtst-test-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir(&d)?;
    let fresh = || Chain::new(qtst(), Some(Store::open(&d).unwrap()));
    let mut c = fresh();
    let time = c.initial.timestamp;
    let start = time + 1000;
    let mut genesis = c.state().template([3; 32], None, time)?;
    genesis.seal(
        [7; 32],
        qoin_primitives::tape_b::WaveHalf::full(genesis.wave_seed(), false),
    );
    while !c.worker.valid(&genesis.h, &qtst())? {
        genesis.h.nonce += 1;
    }
    c.ingest_from(genesis, From::Mined, start)?;
    drop(c);
    let mut c = fresh();
    c.load(&d)?;
    let mut next = c.state().template([3; 32], None, time + 300)?;
    next.seal(
        [8; 32],
        qoin_primitives::tape_b::WaveHalf::full(next.wave_seed(), false),
    );
    for gap in [0, 1, 58, 215, 299] {
        assert!(c.state().template([3; 32], None, time + gap).is_err());
        let mut invalid = next.clone();
        invalid.h.timestamp = time + gap;
        assert!(c
            .ingest_from(invalid, From::Mined, start + 400)
            .unwrap_err()
            .to_string()
            .contains("300 seconds"));
    }
    while !c.worker.valid(&next.h, &qtst())? {
        next.h.nonce += 1;
    }
    let mut future = next.clone();
    future.h.timestamp = start + 1;
    assert_eq!(
        c.ingest_from(future, From::Mined, start).unwrap_err().to_string(),
        "future timestamp"
    );
    assert_eq!(
        c.ingest_from(next.clone(), From::Mined, start + 299)
            .unwrap_err()
            .to_string(),
        "QTST reward clock locked"
    );
    assert_eq!(c.state().issued, 1337013370);
    c.ingest_from(next, From::Mined, start + 300)?;
    assert_eq!(c.state().issued, 2674026740);
    fs::remove_dir_all(d)?;
    Ok(())
}

#[test]
fn no_shortcut_for_first_reward() -> R<()> {
    let mut c = Chain::new(qtst(), None);
    let raw = c.request(&format!("template {} -", hex::encode([5u8; 32])))?;
    let b = Block::parse(&hex::decode(&raw)?)?;
    let seed = b.wave_seed();
    let seal = |digest: Hash| format!("seal {} {}", hex::encode(seed), hex::encode(digest));
    let finish = |bytes: &str| format!("finish {bytes} {}", hex::encode(EMPTY));
    assert!(c.request(&format!("submit {raw}")).is_err());
    assert!(c.request(&finish(&raw)).is_err());
    assert!(c
        .request(&seal(EMPTY))
        .unwrap_err()
        .to_string()
        .contains("incomplete"));
    c.round.as_mut().unwrap().started -= std::time::Duration::from_secs(151);
    assert!(c
        .request(&seal(EMPTY))
        .unwrap_err()
        .to_string()
        .contains("waveform mismatch"));
    let good = c.request(&seal(qoin_primitives::tape_b::WaveHalf::full(seed, false)))?;
    let mut modified = Block::parse(&hex::decode(&good)?)?;
    modified.payout += 1;
    assert!(c
        .request(&finish(&hex::encode(modified.bytes())))
        .unwrap_err()
        .to_string()
        .contains("different challenge"));
    assert!(c
        .request(&finish(&good))
        .unwrap_err()
        .to_string()
        .contains("Part B incomplete"));
    c.round.as_mut().unwrap().started -= std::time::Duration::from_secs(151);
    assert!(c
        .request(&finish(&good))
        .unwrap_err()
        .to_string()
        .contains("Part B waveform mismatch"));
    c.round = None;
    assert!(c.request(&finish(&good)).is_err());
    assert_eq!(c.state().issued, 0);
    Ok(())
}

#[test]
fn pool_snapshot_and_replay() -> R<()> {
    let net = qoin_consensus::om_id();
    let mut chain = Chain::new(net, None);
    let mut proof = qoin_consensus::Share{owner:[2;32], nonce:0, tone: qoin_consensus::NO_TONE};
    while !proof.valid(net,0,chain.initial.bits()?,&mut chain.worker)? { proof.nonce+=1; }
    let submit = format!("share {} {} {}",hex::encode(net),hex::encode(proof.owner),proof.nonce);
    chain.request(&submit)?;
    assert!(chain.request(&submit).is_err());
    let raw = chain.request(&format!("template {} -",hex::encode([1u8;32])))?;
    let mut b = Block::parse(&hex::decode(raw)?)?;
    assert_eq!(b.shares(), &[proof]);
    b.seal([11;32],qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(),false));
    while !chain.worker.valid(&b.h,&net)? { b.h.nonce+=1; }
    chain.ingest_from(b.clone(),From::Relayed,b.h.timestamp)?;
    assert!(chain.pending.is_empty());
    assert!(chain.request(&submit).is_err());
    assert_eq!(chain.request("reveal 0")?,format!("{:016X}",b.reveal()));
    assert_eq!(chain.state().coins.len(),2);
    Ok(())
}

#[test]
fn rehearsal_pool_pays_the_whole_round_and_stays_off_mainnet() -> R<()> {
    let net = qoin_consensus::rehearsal_id();
    assert_ne!(net, qoin_consensus::om_id());
    assert_ne!(net, mainnet_id());
    let node = || Chain::new(net, None);
    let (mut chain, mut peer) = (node(), node());
    assert!(chain.request("status")?.starts_with("OM-REHEARSAL "));
    let bits = chain.initial.bits()?;
    let share = |c: &mut Chain, parent: Hash, height: u64, from: u64| -> R<String> {
        let mut p = qoin_consensus::Share { owner: [2; 32], nonce: from, tone: 7 };
        while !p.valid_on(net, parent, height, bits, &mut c.worker)? { p.nonce += 1; }
        Ok(format!("share {} {} {} 852", hex::encode(parent), hex::encode(p.owner), p.nonce))
    };
    let miner = hex::encode([1u8; 32]);
    assert!(chain.request(&format!("template {miner} -")).is_err());
    // Block 0 starts, then a listener mines during it.
    let mut b0 = Block::parse(&hex::decode(chain.request(&format!("template {miner} - 528"))?)?)?;
    let submit = share(&mut chain, net, 0, 0)?;
    chain.request(&submit)?;
    assert!(chain.request(&submit).is_err());
    let finish = |c: &mut Chain, b: &mut Block| -> R<String> {
        b.seal([11; 32], qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false));
        while !c.worker.valid(&b.h, &net)? { b.h.nonce += 1; }
        c.ingest_from(b.clone(), From::Relayed, b.h.timestamp)
    };
    assert!(finish(&mut chain, &mut b0)?.contains("payout=13.37013370"));
    // The same bytes never verify on the OM anchor or the mainnet candidate.
    for other in [qoin_consensus::om_id(), mainnet_id()] {
        assert!(State::new(other).verify(&b0, &mut Worker::default()).is_err());
    }
    // An icelinker checks block 0's sine during block 1's round.
    let sine = chain.state().parent_sine();
    let mut v = qoin_consensus::Verify { owner: [5; 32], nonce: 0 };
    while !v.valid_on(net, b0.h.block_id(), sine, 1, chain.state().bits()?, &mut chain.worker)? { v.nonce += 1; }
    chain.request(&format!("verify {} {} {}", hex::encode(b0.h.block_id()), hex::encode(v.owner), v.nonce))?;
    // A peer that has block 0 can take over both waiting proofs.
    peer.ingest_from(b0.clone(), From::Relayed, b0.h.timestamp)?;
    let pool = chain.request("pool")?;
    assert_eq!(pool.lines().count(), 3);
    for line in pool.lines().skip(1) { peer.request(line)?; }
    assert_eq!(peer.request("pool")?, pool);
    // Block 1 pays the listener for the round it mined in; block 2 pays the icelinker.
    let next = |c: &mut Chain, time: u64| -> R<Block> {
        let s = c.state();
        let mut b = s.template([1; 32], None, time)?;
        b.include_shares(c.ready.1.list())?;
        b.include_verifiers(c.ready.2.list())?;
        b.set_tone(4)?;
        finish(c, &mut b)?;
        Ok(b)
    };
    let b1 = next(&mut chain, b0.h.timestamp + 300)?;
    assert_eq!(b1.shares().len(), 1);
    let paid = &chain.state().coins[&b1.reward_id([2; 32])];
    assert!(paid.value > 0 && paid.unlock == 61);
    let b2 = next(&mut chain, b0.h.timestamp + 600)?;
    assert_eq!(chain.state().coins[&b2.reward_id([5; 32])].value, b2.payout / 5);
    // Three blocks at 10% and 5% are held.
    assert_eq!(chain.request("reserves")?, "training=4.01104011 audit=2.00552004");
    assert!(chain.request(&submit).is_err());
    Ok(())
}

#[cfg(test)]
fn scratch(name: &str) -> R<PathBuf> {
    let dir = env::temp_dir().join(format!("{name}-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()));
    fs::create_dir(&dir)?;
    Ok(dir)
}

/// Restart with a wrong clock, take over an older node's block files, accept
/// the same blocks on a node that shares nothing, and refuse a damaged store.
#[test]
fn restart_needs_no_clock_and_refuses_damage() -> R<()> {
    let base = scratch("qtst-recover")?;
    let dir = |n: &str| -> R<PathBuf> { let d = base.join(n); fs::create_dir_all(&d)?; Ok(d) };
    let open = |d: &PathBuf| -> R<Chain> { Ok(Chain::new(qtst(), Some(Store::open(d)?))) };
    let solve = |c: &mut Chain, time: u64| -> R<Block> {
        let mut b = c.state().template([3; 32], None, time)?;
        b.seal([7; 32], qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false));
        while !c.worker.valid(&b.h, &qtst())? { b.h.nonce += 1; }
        Ok(b)
    };
    let a = dir("a")?;
    let mut c = open(&a)?;
    let time = c.initial.timestamp;
    let g = solve(&mut c, time)?;
    c.ingest_from(g.clone(), From::Mined, time + 1000)?;
    let n = solve(&mut c, time + 300)?;
    // A store lets only one node in at a time.
    assert!(Store::open(&a).is_err());
    c.ingest_from(n.clone(), From::Mined, time + 1300)?;
    let (issued, tip) = (c.state().issued, c.tip);
    drop(c);
    // `load` never asks for the time, and keeps the recorded admission times.
    let mut c = open(&a)?;
    c.load(&a)?;
    assert_eq!((c.state().issued, c.tip, c.due(&tip)?), (issued, tip, time + 1600));
    assert_eq!(c.at(1)?.block.bytes(), n.bytes());

    // Another node, with its own folder, takes the same blocks from a relay.
    let b = dir("b")?;
    let mut other = open(&b)?;
    for x in [&g, &n] {
        other.ingest_from(x.clone(), From::Relayed, time + 1300)?;
    }
    assert!(other.state() == c.state() && other.tip == tip);
    // It goes on mining, no faster than one block in 300 seconds.
    let next = solve(&mut other, time + 600)?;
    assert_eq!(other.ingest_from(next.clone(), From::Mined, time + 599).unwrap_err().to_string(), "future timestamp");
    assert_eq!(other.ingest_from(next.clone(), From::Relayed, time + 599).unwrap_err().to_string(), "future timestamp");
    other.ingest_from(next, From::Mined, time + 600)?;
    assert_eq!(other.state().issued, issued + 1_337_013_370);

    // Files from before the database: read once, checked, left in place.
    let old = dir("old")?;
    assert_eq!(c.store.as_ref().unwrap().export(&old)?, 2);
    for _ in 0..2 {
        let mut moved = open(&old)?;
        moved.load(&old)?;
        assert!(moved.tip == tip && moved.store.as_ref().unwrap().keys()?.len() == 2);
    }
    assert_eq!(fs::read_dir(&old)?.filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "blk")).count(), 2);
    drop(c);

    // One changed byte of a stored block stops the node instead of changing the chain.
    let file = a.join(store::FILE);
    let mut raw = fs::read(&file)?;
    let (needle, mut hits) = (n.bytes()[..104].to_vec(), 0);
    for at in 0..raw.len() - needle.len() {
        if raw[at..at + needle.len()] == needle[..] {
            raw[at + 16] ^= 1;
            hits += 1;
        }
    }
    assert!(hits > 0);
    fs::write(&file, raw)?;
    assert!(open(&a).and_then(|mut c| c.load(&a)).is_err());
    fs::remove_dir_all(base)?;
    Ok(())
}

/// Two nodes with separate stores over the sealed port: keys are checked both
/// ways, the follower catches up, and local commands stay local.
#[test]
fn sealed_peers_sync_and_strangers_are_refused() -> R<()> {
    use qoin_p2p::{Identity, Link};
    let net = [9; 32];
    // The chain and its RandomX worker stay on the thread that opened them.
    let run = |dir: PathBuf| {
        let (jobs, inbox) = mpsc::channel::<Job>();
        thread::spawn(move || { let mut chain = Chain::new(net, Some(Store::open(&dir).unwrap())); chain.load(&dir).unwrap(); for job in inbox {
            let r = if job.public && !public_command(&job.line) { "ERR not available on the public port".into() }
                else { chain.request(&job.line).unwrap_or_else(|e| format!("ERR {e}")) };
            let _ = job.reply.send(r);
        } });
        jobs
    };
    let (da, db) = (scratch("sealed-a")?, scratch("sealed-b")?);
    let mut a = Chain::new(net, Some(Store::open(&da)?));
    for _ in 0..4 {
        let mut b = a.state().template([1; 32], None, 1)?;
        while !a.worker.valid(&b.h, &net)? { b.h.nonce += 1; }
        a.ingest(b, From::Relayed)?;
    }
    drop(a);
    let (a, b) = (run(da.clone()), run(db.clone()));
    let key = da.join("node.fotr");
    let server = Arc::new(peers::identity(&key)?);
    assert_eq!(peers::identity(&key)?.public().fingerprint(), server.public().fingerprint());
    let (friend, stranger) = (Identity::generate()?, Identity::generate()?);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let at = listener.local_addr()?;
    let peer = format!("fotr://{at}#{}", server.public().fingerprint());
    let allowed = peers::keys(&friend.public().fingerprint())?;
    { let (a, server) = (a.clone(), server.clone()); thread::spawn(move || peers::serve(listener, server, allowed, a)); }

    for who in [None, Some(&stranger)] {
        assert!(Link::open(&peer, who)?.ask("status").unwrap_err().contains("does not know your key"));
    }
    let wrong = format!("fotr://{at}#{}", stranger.public().fingerprint());
    assert!(Link::open(&wrong, Some(&friend)).is_err());
    // A plain client on the sealed port gets nothing.
    assert!(qoin_p2p::rpc(at.port(), "status").is_err());
    let mut link = Link::open(&peer, Some(&friend))?;
    for local in ["template x -", "follow 00", "seal 00 00"] {
        assert!(link.ask(local).unwrap_err().contains("not available"));
    }
    pull(&peer, Some(&friend), &b)?;
    assert_eq!(ask(&b, "status".into(), false), ask(&a, "status".into(), false));
    assert!(ask(&b, "status".into(), false).unwrap().split(' ').nth(2) == Some("4"));
    fs::remove_dir_all(da)?;
    fs::remove_dir_all(db)?;
    Ok(())
}

#[test]
fn gated_networks_never_use_plain_peers() {
    let (plain, sealed) = (vec!["10.0.0.1:47101".to_owned()], vec!["fotr://10.0.0.1:47120#00".to_owned()]);
    for net in [qtst(), mainnet_id()] {
        assert!(check_peers(net, true, &[], false).is_err());
        assert!(check_peers(net, false, &plain, false).is_err());
        assert!(check_peers(net, false, &sealed, true).is_err());
        assert!(check_peers(net, false, &sealed, false).is_ok());
    }
    assert!(check_peers([9; 32], true, &plain, true).is_ok());
}

/// Old states dropped from memory, a restart, and a peer's branch
/// that leaves the chain before the oldest state in memory.
#[test]
fn long_chain_restart_and_deep_branch() -> R<()> {
    let dir = scratch("qdev-long")?;
    let net = [9; 32];
    let open = || { let mut c = Chain::new(net, Some(Store::open(&dir).unwrap())); c.index.keep = 8; c };
    let mine = |c: &mut Chain, from: &State, owner: u8| -> R<Block> {
        let mut b = from.template([owner; 32], None, 1)?;
        while !c.worker.valid(&b.h, &net)? {
            b.h.nonce += 1;
        }
        Ok(b)
    };
    // QOIN_LONG_TEST=530 passes the old limit. In release that takes five minutes.
    let long = env::var("QOIN_LONG_TEST").map_or(Ok(30), |n| n.parse::<u64>())?;
    let mut c = open();
    let mut early = None;
    for n in 0..long {
        let from = c.state().clone();
        let b = mine(&mut c, &from, 1)?;
        c.ingest(b, From::Relayed)?;
        if n == 4 {
            early = Some(c.state().clone());
        }
    }
    assert_eq!(c.state().next, long);
    assert_eq!(c.entries.values().filter(|e| e.state.is_some()).count(), 8);
    assert_eq!(c.at(3)?.block.h.height, 3);
    assert!(c.at(long).is_err());

    // Restart. The blocks were verified before, so no proof of work is needed.
    let (state, tape) = (c.state().clone(), c.at(long - 1)?.tape);
    assert!(c.entries.values().all(|e| e.block.is_none()));
    drop(c);
    let started = Instant::now();
    let mut r = open();
    r.load(&dir)?;
    println!("reloaded {long} blocks in {:?}", started.elapsed());
    assert!(*r.state() == state && r.at(long - 1)?.tape == tape);

    // A longer branch from height 5. A stranger can't start it; a peer we follow can.
    let mut side = early.expect("mined");
    for n in side.next..=long {
        let b = mine(&mut r, &side, 2)?;
        side = side.replay(&b)?;
        let raw = hex::encode(b.bytes());
        if n == 5 {
            assert!(r.request(&format!("submit {raw}")).unwrap_err().to_string().contains("too far back"));
        }
        r.request(&format!("follow {raw}"))?;
    }
    assert!(*r.state() == side && r.state().next == long + 1);
    assert_eq!((r.at(4)?.block.miner, r.at(5)?.block.miner, r.at(long)?.block.miner), ([1; 32], [2; 32], [2; 32]));
    // And the restart after a reorganisation lands on the same tip.
    let (tip, best) = (r.tip, r.index.best.clone());
    drop(r);
    let mut again = open();
    again.load(&dir)?;
    assert!(again.tip == tip && again.index.best == best);
    drop(again);
    fs::remove_dir_all(dir)?;
    Ok(())
}
