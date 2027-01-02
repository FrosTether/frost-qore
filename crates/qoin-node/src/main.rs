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
use index::Index;
type R<T> = Result<T, Box<dyn std::error::Error>>;
struct Entry {
    block: Block,
    /// Dropped for old blocks; see `Index::keep`.
    state: Option<State>,
    tape: Hash,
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
    dir: PathBuf,
    receipts: PathBuf,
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
    // Shared by the two loopback nodes. The timestamp is local admission policy,
    // independent of the mandatory 300-second header rule. Only validated
    // blocks may create a receipt. A relay can reuse the exact same receipt.
    fn receipt(&self, id: &Hash) -> PathBuf {
        self.receipts.join(hex::encode(id))
    }
    fn due(&self, parent: &Hash) -> R<u64> {
        if self.initial.net != qtst() || *parent == self.initial.net {
            return Ok(0);
        }
        let time = fs::read_to_string(self.receipt(parent))?.parse::<u64>()?;
        Ok(time.checked_add(300).ok_or("time overflow")?)
    }
    fn write_receipt(&self, path: &std::path::Path, time: u64) -> R<()> {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = File::create_new(&tmp)?;
        write!(file, "{time}")?;
        file.sync_all()?;
        let result = fs::hard_link(&tmp, path);
        fs::remove_file(tmp)?;
        if let Err(e) = result {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e.into());
            }
        }
        File::open(&self.receipts)?.sync_all()?;
        Ok(())
    }
    /// Reloading blocks this node already stored, or block files copied from
    /// another machine. Admission timing was enforced when the block was first
    /// accepted; consensus still enforces proof, Part A and 300 s header
    /// spacing. A missing receipt is rebuilt from the header timestamp, and the
    /// wall clock is not consulted, so restart and recovery need neither the
    /// old receipts folder nor a correct clock.
    fn reload_time(&self, id: &Hash, parent: &Hash, header_time: u64) -> R<()> {
        let path = self.receipt(id);
        if !path.try_exists()? {
            self.write_receipt(&path, header_time)?;
        }
        let seen = fs::read_to_string(path)?.parse::<u64>()?;
        if seen < self.due(parent)? {
            return Err("invalid reward clock receipt".into());
        }
        Ok(())
    }
    fn record_time(&self, id: &Hash, parent: &Hash, clock: u64, persist: bool) -> R<()> {
        let path = self.receipt(id);
        let due = self.due(parent)?;
        if clock < due {
            return Err("QTST reward clock locked".into());
        }
        if persist && !path.try_exists()? {
            let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
            let mut file = File::create_new(&tmp)?;
            write!(file, "{clock}")?;
            file.sync_all()?;
            let result = fs::hard_link(&tmp, &path);
            fs::remove_file(tmp)?;
            if let Err(e) = result {
                if e.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(e.into());
                }
            }
            File::open(&self.receipts)?.sync_all()?;
        }
        let seen = fs::read_to_string(path)?.parse::<u64>()?;
        if seen < due || seen > clock {
            return Err("invalid reward clock receipt".into());
        }
        Ok(())
    }

    fn state(&self) -> &State {
        self.entries
            .get(&self.tip)
            .map_or(&self.initial, |e| e.state.as_ref().expect("the tip keeps its state"))
    }
    fn ingest(&mut self, b: Block, persist: bool) -> R<String> {
        self.ingest_at(b, persist, now()?)
    }
    fn ingest_at(&mut self, b: Block, persist: bool, clock: u64) -> R<String> {
        let id = b.h.block_id();
        if self.entries.contains_key(&id) {
            return Err("duplicate block".into());
        }
        // Future-timestamp checks are admission policy for new blocks only, and
        // use this node's own clock. Reloading saved blocks must work even with a
        // wrong clock (see restart_and_recovery_without_receipts_or_clock).
        if persist {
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
        let known = if persist { None } else { self.index.known(&id, &b) };
        let state = match known {
            Some(_) => parent.replay(&b)?,
            None => parent.verify(&b, &mut self.worker)?,
        };
        if self.initial.net == qtst() && !self.receipts.as_os_str().is_empty() {
            if persist {
                self.record_time(&id, &b.h.prev_block_id, clock, persist)?;
            } else {
                self.reload_time(&id, &b.h.prev_block_id, b.h.timestamp)?;
            }
        }
        let tape = known.unwrap_or_else(|| record(&b.wave_seed(), &prev).1);
        let label = format!("{:06}-{}.blk", b.h.height, hex::encode(id));
        if persist {
            let tmp = self
                .dir
                .join(format!(".{label}.{}.tmp", std::process::id()));
            let mut f = File::create_new(&tmp)?;
            f.write_all(&b.bytes())?;
            f.sync_all()?;
            fs::rename(tmp, self.dir.join(label))?;
            File::open(&self.dir)?.sync_all()?;
        }
        if known.is_none() && !self.dir.as_os_str().is_empty() {
            self.index.note(&self.dir, &id, &b, &tape)?;
        }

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
                block: b,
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
            let height = e.block.h.height as usize;
            if self.index.best.get(height) == Some(&id) {
                break;
            }
            path.push(id);
            id = e.block.h.prev_block_id;
        }
        self.index.best.truncate(self.entries.get(&id).map_or(0, |e| e.block.h.height as usize + 1));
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
                    at = e.block.h.prev_block_id;
                }
            }
        };
        if path.is_empty() {
            return Ok(());
        }
        for step in path.iter().rev() {
            state = state.replay(&self.entries[step].block)?;
        }
        self.entries.get_mut(&id).expect("found above").state = Some(state);
        self.keep_state(id);
        Ok(())
    }
    fn at(&self, height: u64) -> R<&Entry> {
        if self.index.best.is_empty() {
            return Err("empty".into());
        }
        let id = usize::try_from(height).ok().and_then(|h| self.index.best.get(h)).ok_or("unknown height")?;
        self.entries.get(id).ok_or_else(|| "parent".into())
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
                let result = self.ingest(b, true)?;
                self.round = None;
                Ok(result)
            }
            ["submit", bytes] => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                if s.net == qtst() && !self.receipt(&b.h.block_id()).is_file() {
                    return Err("complete both phases before relay".into());
                }
                self.ingest(b, true)
            }
            // From a peer this node chose to follow. The branch may leave our
            // chain anywhere, so an old state is worked out again if needed.
            ["follow", bytes] => {
                let b = Block::parse(&hex::decode(bytes)?)?;
                if s.net == qtst() {
                    return Err("QTST does not follow peers".into());
                }
                if self.entries.contains_key(&b.h.prev_block_id) && !self.entries.contains_key(&b.h.block_id()) {
                    self.restore(b.h.prev_block_id)?;
                }
                self.ingest(b, true)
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
    let receipts = env::var_os("QTST_RECEIPTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("receipts"));
    if net == qtst() {
        fs::create_dir_all(&receipts)?;
    }
    let mut chain = Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None,
        round: None,
        receipts,
        dir,
        initial: State::new(net),
        tip: net,
        entries: BTreeMap::new(), index: Index::default(),
        worker: Worker::default(),
    };
    let mut files = vec![];
    for f in fs::read_dir(&chain.dir)? {
        let p = f?.path();
        if p.extension().is_some_and(|e| e == "blk") {
            files.push(p)
        }
    }
    // By height. Names gain a digit past a million blocks.
    files.sort_by_key(|p: &PathBuf| (p.as_os_str().len(), p.clone()));
    chain.index.load(&chain.dir)?;
    for p in files {
        if p.metadata()?.len() > qoin_consensus::MAX_BLOCK_BYTES as u64 {
            return Err("oversize block".into());
        }
        let b = Block::parse(&fs::read(&p)?)?;
        let expected = format!("{:06}-{}.blk", b.h.height, hex::encode(b.h.block_id()));
        if p.file_name().unwrap() != expected.as_str() {
            return Err("block filename mismatch".into());
        }
        chain.ingest(b, false)?;
    }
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
    if (public.is_some() || !peers.is_empty()) && !open_network(net) {
        return Err("QTST and QOIN-RC stay loopback only: no public port or peers".into());
    }
    if let Some(addr) = public {
        let listener = TcpListener::bind(&addr)?;
        println!("public {} (read, relay and shares only)", listener.local_addr()?);
        let jobs = jobs.clone();
        thread::spawn(move || serve_public(listener, jobs));
    }
    if !peers.is_empty() {
        let jobs = jobs.clone();
        thread::spawn(move || follow(peers, jobs));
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

/// Networks that may open a public port or follow peers.
fn open_network(net: Hash) -> bool {
    net != qtst() && net != mainnet_id()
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
fn follow(peers: Vec<String>, jobs: mpsc::Sender<Job>) {
    loop {
        for peer in &peers {
            if let Err(e) = pull(peer, &jobs) {
                println!("peer {peer}: {e}");
            }
        }
        thread::sleep(Duration::from_secs(20));
    }
}

fn pull(peer: &str, jobs: &mpsc::Sender<Job>) -> Result<(), String> {
    let ours = ask(jobs, "status".into(), false).ok_or("node busy")?;
    let theirs = qoin_p2p::rpc(peer, "status")?;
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
        Ok(qoin_p2p::rpc(peer, &get)? == ask(jobs, get, false).ok_or("node busy")?)
    })?;
    for n in start..height {
        let block = qoin_p2p::rpc(peer, &format!("get {n}"))?;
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
fn pull_pool(peer: &str, jobs: &mpsc::Sender<Job>) -> Result<(), String> {
    let Ok(pool) = qoin_p2p::rpc(peer, "pool") else { return Ok(()) };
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
    let mut c = Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None,
        round: None,
        dir: PathBuf::new(),
        receipts: PathBuf::new(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(), index: Index::default(),
        worker: Worker::default(),
    };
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
        c.ingest_at(b, false, t + 400000)?;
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
        c.ingest_at(b, false, t + 400000)?;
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
    let fresh = || Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None,
        round: None,
        dir: d.clone(),
        receipts: d.clone(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(), index: Index::default(),
        worker: Worker::default(),
    };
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
    c.ingest_at(genesis.clone(), true, start)?;
    let mut c = fresh();
    c.ingest_at(genesis, false, start + 10)?;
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
            .ingest_at(invalid, true, start + 400)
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
        c.ingest_at(future, true, start).unwrap_err().to_string(),
        "future timestamp"
    );
    assert_eq!(
        c.ingest_at(next.clone(), true, start + 299)
            .unwrap_err()
            .to_string(),
        "QTST reward clock locked"
    );
    assert_eq!(c.state().issued, 1337013370);
    c.ingest_at(next, true, start + 300)?;
    assert_eq!(c.state().issued, 2674026740);
    fs::remove_dir_all(d)?;
    Ok(())
}

#[test]
fn no_shortcut_for_first_reward() -> R<()> {
    let mut c = Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None,
        round: None,
        dir: PathBuf::new(),
        receipts: PathBuf::new(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(), index: Index::default(),
        worker: Worker::default(),
    };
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
    let mut chain = Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None, round: None, dir: PathBuf::new(),
        receipts: PathBuf::new(), initial: State::new(net), tip: net,
        entries: BTreeMap::new(), index: Index::default(), worker: Worker::default(),
    };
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
    chain.ingest_at(b.clone(),false,b.h.timestamp)?;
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
    let node = || Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None, round: None, dir: PathBuf::new(),
        receipts: PathBuf::new(), initial: State::new(net), tip: net,
        entries: BTreeMap::new(), index: Index::default(), worker: Worker::default(),
    };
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
        c.ingest_at(b.clone(), false, b.h.timestamp)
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
    peer.ingest_at(b0.clone(), false, b0.h.timestamp)?;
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

#[test]
fn restart_and_recovery_without_receipts_or_clock() -> R<()> {
    let base = env::temp_dir().join(format!(
        "qtst-recover-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    let (blocks, old, new) = (base.join("blocks"), base.join("old"), base.join("new"));
    for d in [&blocks, &old, &new] {
        fs::create_dir_all(d)?;
    }
    let chain = |receipts: &PathBuf| Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None, round: None, dir: blocks.clone(),
        receipts: receipts.clone(), initial: State::new(qtst()), tip: qtst(),
        entries: BTreeMap::new(), index: Index::default(), worker: Worker::default(),
    };
    let mine = |c: &mut Chain, time: u64, clock: u64| -> R<Block> {
        let mut b = c.state().template([3; 32], None, time)?;
        b.seal([7; 32], qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false));
        while !c.worker.valid(&b.h, &qtst())? { b.h.nonce += 1; }
        c.ingest_at(b.clone(), true, clock)?;
        Ok(b)
    };
    let mut c = chain(&old);
    let time = c.initial.timestamp;
    let g = mine(&mut c, time, time + 1000)?;
    let n = mine(&mut c, time + 300, time + 1300)?;
    let issued = c.state().issued;
    let reload = |c: &mut Chain, clock: u64| -> R<()> {
        let mut files: Vec<_> = fs::read_dir(&blocks)?.map(|f| f.map(|f| f.path())).collect::<Result<_, _>>()?;
        files.retain(|p| p.extension().is_some_and(|e| e == "blk"));
        files.sort();
        for p in files {
            c.ingest_at(Block::parse(&fs::read(p)?)?, false, clock)?;
        }
        Ok(())
    };
    // Restart with the old receipts but a clock that is far behind.
    let mut r = chain(&old);
    reload(&mut r, 1)?;
    assert_eq!((r.state().issued, r.tip), (issued, n.h.block_id()));
    // Recovery on a new machine: only the block files, no receipts folder.
    let mut fresh = chain(&new);
    reload(&mut fresh, 1)?;
    assert_eq!((fresh.state().issued, fresh.tip), (issued, n.h.block_id()));
    assert!(fresh.receipt(&g.h.block_id()).is_file());
    let owner = hex::encode([3u8; 32]);
    assert_eq!(fresh.request(&format!("balance {owner}"))?, c.request(&format!("balance {owner}"))?);
    // The recovered node keeps mining; the 300 s reward clock still applies.
    let mut next = fresh.state().template([3; 32], None, time + 600)?;
    next.seal([9; 32], qoin_primitives::tape_b::WaveHalf::full(next.wave_seed(), false));
    while !fresh.worker.valid(&next.h, &qtst())? { next.h.nonce += 1; }
    assert_eq!(
        fresh.ingest_at(next.clone(), true, time + 599).unwrap_err().to_string(),
        "future timestamp"
    );
    fresh.ingest_at(next, true, time + 900)?;
    assert_eq!(fresh.state().issued, issued + 1_337_013_370);
    // A forged early receipt is still refused on reload.
    fs::write(fresh.receipt(&n.h.block_id()), (time + 1).to_string())?;
    let mut forged = chain(&new);
    assert!(reload(&mut forged, 1).is_err());
    fs::remove_dir_all(base)?;
    Ok(())
}

/// Old states dropped from memory, a restart, and a peer's branch
/// that leaves the chain before the oldest state in memory.
#[test]
fn long_chain_restart_and_deep_branch() -> R<()> {
    let dir = env::temp_dir().join(format!("qdev-long-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()));
    fs::create_dir(&dir)?;
    let net = [9; 32];
    let open = || Chain {
        pending: Default::default(), verifiers: Default::default(), ready: Default::default(), sine: None, round: None,
        dir: dir.clone(), receipts: PathBuf::new(), initial: State::new(net), tip: net,
        entries: BTreeMap::new(), index: { let mut i = Index::default(); i.keep = 8; i }, worker: Worker::default(),
    };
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
        c.ingest(b, true)?;
        if n == 4 {
            early = Some(c.state().clone());
        }
    }
    assert_eq!(c.state().next, long);
    assert_eq!(c.entries.values().filter(|e| e.state.is_some()).count(), 8);
    assert_eq!(c.at(3)?.block.h.height, 3);
    assert!(c.at(long).is_err());

    // Restart. The blocks were verified before, so no proof of work is needed.
    let load = |c: &mut Chain| -> R<()> {
        let mut files: Vec<_> = fs::read_dir(&dir)?.map(|f| f.map(|f| f.path())).collect::<Result<_, _>>()?;
        files.retain(|p| p.extension().is_some_and(|e| e == "blk"));
        files.sort();
        c.index.load(&dir)?;
        for p in files {
            c.ingest(Block::parse(&fs::read(p)?)?, false)?;
        }
        Ok(())
    };
    let started = Instant::now();
    let mut r = open();
    load(&mut r)?;
    println!("reloaded {long} blocks in {:?}", started.elapsed());
    assert!(r.state() == c.state() && r.at(long - 1)?.tape == c.at(long - 1)?.tape);
    // A changed file is not taken on trust, whatever the notes say.
    let mut fake = c.at(long - 1)?.block.clone();
    fake.h.nonce += 1;
    while r.worker.valid(&fake.h, &net)? {
        fake.h.nonce += 1;
    }
    let real = c.at(long - 1)?.block.h.block_id();
    let notes = fs::read_to_string(dir.join("verified-1"))?;
    fs::write(dir.join("verified-1"), notes.replace(&hex::encode(real), &hex::encode(fake.h.block_id())) + "\ncut sho")?;
    let mut f = open();
    f.index.load(&dir)?;
    for n in 0..long - 1 {
        f.ingest(c.at(n)?.block.clone(), false)?;
    }
    assert_eq!(f.ingest(fake, false).unwrap_err().to_string(), "invalid RandomX proof");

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
    let mut again = open();
    load(&mut again)?;
    assert!(again.tip == r.tip && again.index.best == r.index.best);
    fs::remove_dir_all(dir)?;
    Ok(())
}
