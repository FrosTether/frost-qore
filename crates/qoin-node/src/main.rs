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
type R<T> = Result<T, Box<dyn std::error::Error>>;
const LIMIT: usize = 512;
struct Entry {
    block: Block,
    state: State,
    tape: Hash,
}
struct Round {
    started: Instant,
    block: Block,
}
struct Chain {
    pending: std::collections::BTreeSet<qoin_consensus::Share>,
    round: Option<Round>,
    dir: PathBuf,
    receipts: PathBuf,
    initial: State,
    tip: Hash,
    entries: BTreeMap<Hash, Entry>,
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
            .map_or(&self.initial, |e| &e.state)
    }
    fn ingest(&mut self, b: Block, persist: bool) -> R<String> {
        self.ingest_at(b, persist, now()?)
    }
    fn ingest_at(&mut self, b: Block, persist: bool, clock: u64) -> R<String> {
        if self.entries.len() >= LIMIT {
            return Err("bounded development run full".into());
        }
        let id = b.h.block_id();
        if self.entries.contains_key(&id) {
            return Err("duplicate block".into());
        }
        // Future-timestamp checks are admission policy for new blocks only.
        if persist
            && b.h.timestamp > clock.saturating_add(if phased(self.initial.net) { 0 } else { 120 })
        {
            return Err("future timestamp".into());
        }
        let (parent, prev) = if b.h.prev_block_id == self.initial.net {
            (&self.initial, EMPTY)
        } else {
            let e = self
                .entries
                .get(&b.h.prev_block_id)
                .ok_or("unknown parent")?;
            (&e.state, e.tape)
        };
        let state = parent.verify(&b, &mut self.worker)?;
        if self.initial.net == qtst() && !self.receipts.as_os_str().is_empty() {
            if persist {
                self.record_time(&id, &b.h.prev_block_id, clock, persist)?;
            } else {
                self.reload_time(&id, &b.h.prev_block_id, b.h.timestamp)?;
            }
        }
        let (_, tape) = record(&b.wave_seed(), &prev);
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
            self.pending.clear();
            self.tip = id
        }
        self.entries.insert(
            id,
            Entry {
                block: b,
                state,
                tape,
            },
        );
        Ok(line)
    }
    fn at(&self, height: u64) -> R<&Entry> {
        let mut e = self.entries.get(&self.tip).ok_or("empty")?;
        while height < e.block.h.height {
            e = self.entries.get(&e.block.h.prev_block_id).ok_or("parent")?;
        }
        if height != e.block.h.height {
            return Err("unknown height".into());
        }
        Ok(e)
    }
    fn request(&mut self, line: &str) -> R<String> {
        let s = self.state();
        let args: Vec<_> = line.split_ascii_whitespace().collect();
        match args.as_slice() {
            ["share-job"] if qoin_consensus::shared_network(s.net) => {
                Ok(format!("{} {} {}", hex::encode(s.parent), s.next, s.bits()?))
            }
            ["share", parent, owner, nonce] if qoin_consensus::shared_network(s.net) => {
                let share = qoin_consensus::Share {owner: parse_hash(owner)?, nonce: nonce.parse()?};
                let job = (s.parent, s.next, s.bits()?);
                if parse_hash(parent)? != job.0 || self.pending.contains(&share)
                    || self.pending.len() >= qoin_consensus::rewards::MAX_SHARES {
                    return Err("stale, duplicate or full share set".into());
                }
                if !share.valid_on(s.net, job.0, job.1, job.2, &mut self.worker)? {
                    return Err("invalid share".into());
                }
                self.pending.insert(share);
                Ok("queued for next template on this parent".into())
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
            ["resolve", name] => {
                qoin_consensus::name_code(name)?;
                Ok(hex::encode(
                    s.names.get(*name).ok_or("name not registered")?,
                ))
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
                let mut rows = String::from("UTXO");
                for (id, c) in &s.coins {
                    if c.owner == owner {
                        rows.push_str(&format!("\n{} {} {}", hex::encode(id), c.value, c.unlock))
                    }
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
            ["template", miner, payment] => {
                let tx = if *payment == "-" {
                    None
                } else {
                    Some(Payment::parse(&hex::decode(payment)?)?)
                };
                let strict = phased(s.net);
                let ts = now()?
                    .checked_add(if strict { 300 } else { 0 })
                    .ok_or("clock")?;
                let mut b = s.template(parse_hash(miner)?, tx, ts)?;
                if qoin_consensus::shared_network(s.net) {
                    b.include_shares(self.pending.iter().copied().collect())?;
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
            _ => Err("unknown command".into()),
        }
    }
}
fn main() -> R<()> {
    let a: Vec<_> = env::args().collect();
    if a.len() >= 3 && a[1] == "--audit-shared" {
        let mut state = State::new(qoin_consensus::om_id());
        let mut verifier = Worker::default();
        for path in &a[2..] {
            let mut raw = Vec::new();
            File::open(path)?.take(8193).read_to_end(&mut raw)?;
            if raw.len() > 8192 { return Err("oversize OM block".into()); }
            let block = Block::parse(&raw)?;
            if block.h.timestamp > now()? {return Err("future timestamp".into());}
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
        return Err("qoin-node DATA_ROOT PORT NETWORK_HEX|QTST|QOIN-RC|OM-REHEARSAL".into());
    }
    let net = if matches!(a[3].as_str(), "QOIN-RC" | "QOIN-RC-EMPTY") {
        mainnet_id()
    } else if a[3] == "QTST" {
        qtst()
    } else if a[3] == "OM-REHEARSAL" {
        // Private, zero-value run of the OM shared-reward rules on its own
        // network id. Loopback only, like every other mode of this node.
        qoin_consensus::rehearsal_id()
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
    let mut chain = load(dir, receipts, net)?;
    if net == mainnet_id() && a[3] != "QOIN-RC-EMPTY" && chain.entries.is_empty() {
        let bytes = hex::decode(include_str!("../../../scripts/rc-genesis.hex").trim())?;
        chain.ingest(Block::parse(&bytes)?, true)?;
    }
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
    run(&mut chain, inbox);
    Ok(())
}

/// Open a node's chain from the stored `.blk` files in `dir`.
fn load(dir: PathBuf, receipts: PathBuf, net: Hash) -> R<Chain> {
    let mut chain = Chain {
        pending: Default::default(),
        round: None,
        receipts,
        dir,
        initial: State::new(net),
        tip: net,
        entries: BTreeMap::new(),
        worker: Worker::default(),
    };
    let mut files = vec![];
    for f in fs::read_dir(&chain.dir)? {
        let p = f?.path();
        if p.extension().is_some_and(|e| e == "blk") {
            files.push(p)
        }
    }
    files.sort();
    for p in files {
        if p.metadata()?.len() > 5551 {
            return Err("oversize block".into());
        }
        let b = Block::parse(&fs::read(&p)?)?;
        let expected = format!("{:06}-{}.blk", b.h.height, hex::encode(b.h.block_id()));
        if p.file_name().unwrap() != expected.as_str() {
            return Err("block filename mismatch".into());
        }
        chain.ingest(b, false)?;
    }
    Ok(chain)
}

/// Answer request lines until every listener and follower has gone.
fn run(chain: &mut Chain, inbox: mpsc::Receiver<Job>) {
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
}

struct Job {
    line: String,
    public: bool,
    reply: mpsc::Sender<String>,
}

/// Commands a stranger may send. Mining rounds (template, seal, finish) and
/// everything that touches local state other than validated relay stay on
/// the loopback port.
const PUBLIC: &[&str] = &[
    "status", "get", "tape", "balance", "coins", "resolve", "handle", "qlc", "reveal",
    "share-job", "share", "submit",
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
        return Ok(());
    }
    let height: u64 = t[2].parse().map_err(|_| "bad status")?;
    if height > LIMIT as u64 {
        return Err("peer outside the bounded run".into());
    }
    for n in 0..height {
        let block = qoin_p2p::rpc(peer, &format!("get {n}"))?;
        if block.len() > 2 * 5551 || !block.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("bad block from peer".into());
        }
        let result = ask(jobs, format!("submit {block}"), false).ok_or("node busy")?;
        if let Some(e) = result.strip_prefix("ERR ") {
            if e != "duplicate block" {
                return Err(format!("height {n}: {e}"));
            }
        }
    }
    Ok(())
}

#[test]
fn shorter_harder_chain_wins() -> R<()> {
    let mut c = Chain {
        pending: Default::default(),
        round: None,
        dir: PathBuf::new(),
        receipts: PathBuf::new(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(),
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
            .state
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
        pending: Default::default(),
        round: None,
        dir: d.clone(),
        receipts: d.clone(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(),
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
        pending: Default::default(),
        round: None,
        dir: PathBuf::new(),
        receipts: PathBuf::new(),
        initial: State::new(qtst()),
        tip: qtst(),
        entries: BTreeMap::new(),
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
        pending: Default::default(), round: None, dir: PathBuf::new(),
        receipts: PathBuf::new(), initial: State::new(net), tip: net,
        entries: BTreeMap::new(), worker: Worker::default(),
    };
    let mut proof = qoin_consensus::Share{owner:[2;32], nonce:0};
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
fn rehearsal_pool_pays_shares_and_stays_off_mainnet() -> R<()> {
    let net = qoin_consensus::rehearsal_id();
    assert_ne!(net, qoin_consensus::om_id());
    assert_ne!(net, mainnet_id());
    let mut chain = Chain {
        pending: Default::default(), round: None, dir: PathBuf::new(),
        receipts: PathBuf::new(), initial: State::new(net), tip: net,
        entries: BTreeMap::new(), worker: Worker::default(),
    };
    assert!(chain.request("status")?.starts_with("OM-REHEARSAL "));
    let job = chain.request("share-job")?;
    assert!(job.starts_with(&hex::encode(net)));
    let bits = chain.initial.bits()?;
    let mut proof = qoin_consensus::Share { owner: [2; 32], nonce: 0 };
    while !proof.valid_on(net, net, 0, bits, &mut chain.worker)? { proof.nonce += 1; }
    let submit = format!("share {} {} {}", hex::encode(net), hex::encode(proof.owner), proof.nonce);
    chain.request(&submit)?;
    assert!(chain.request(&submit).is_err());
    let raw = chain.request(&format!("template {} -", hex::encode([1u8; 32])))?;
    let mut b = Block::parse(&hex::decode(raw)?)?;
    assert_eq!(b.h.magic, qoin_primitives::header::REHEARSAL_MAGIC);
    assert_eq!(b.shares(), &[proof]);
    b.seal([11; 32], qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false));
    while !chain.worker.valid(&b.h, &net)? { b.h.nonce += 1; }
    // The same bytes never verify on the OM anchor or the mainnet candidate.
    for other in [qoin_consensus::om_id(), mainnet_id()] {
        assert!(State::new(other).verify(&b, &mut Worker::default()).is_err());
    }
    let line = chain.ingest_at(b.clone(), false, b.h.timestamp)?;
    assert!(line.contains("payout=13.37013370"));
    let s = chain.state();
    assert_eq!(s.issued, 1_337_013_370);
    assert_eq!(s.coins.len(), 2);
    let miner = &s.coins[&b.reward_id([1; 32])];
    let sharer = &s.coins[&b.reward_id([2; 32])];
    assert_eq!(miner.value + sharer.value, 1_337_013_370);
    assert!(miner.value > sharer.value);
    assert_eq!((miner.unlock, sharer.unlock), (60, 60));
    assert!(chain.request(&format!("balance {}", hex::encode([2u8; 32])))?.contains("immature="));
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
        pending: Default::default(), round: None, dir: blocks.clone(),
        receipts: receipts.clone(), initial: State::new(qtst()), tip: qtst(),
        entries: BTreeMap::new(), worker: Worker::default(),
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

#[cfg(test)]
fn temp(tag: &str) -> R<PathBuf> {
    let d = env::temp_dir().join(format!(
        "qoin-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    ));
    fs::create_dir_all(&d)?;
    Ok(d)
}

/// Start a node on its own thread from `dir`, first mining `blocks` blocks
/// with past timestamps. Returns its request sender and the thread handle.
#[cfg(test)]
fn spawn_node(
    dir: PathBuf,
    net: Hash,
    blocks: u64,
) -> R<(mpsc::Sender<Job>, thread::JoinHandle<()>)> {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let (ready, started) = mpsc::channel::<Result<(), String>>();
    let handle = thread::spawn(move || {
        let opened = (|| -> R<Chain> {
            let mut c = load(dir.clone(), dir.join("receipts"), net)?;
            let start = c.initial.timestamp;
            for k in 0..blocks {
                let mut b = c.state().template([1; 32], None, start + 300 * (k + 1))?;
                b.seal([7; 32], qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false));
                while !c.worker.valid(&b.h, &net)? {
                    b.h.nonce += 1;
                }
                c.ingest(b, true)?;
            }
            Ok(c)
        })();
        match opened {
            Ok(mut c) => {
                let _ = ready.send(Ok(()));
                run(&mut c, inbox);
            }
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
            }
        }
    });
    started.recv()??;
    Ok((jobs, handle))
}

#[cfg(test)]
fn status(jobs: &mpsc::Sender<Job>) -> Vec<String> {
    ask(jobs, "status".into(), false)
        .unwrap()
        .split_whitespace()
        .map(String::from)
        .collect()
}

#[test]
fn two_nodes_sync_over_the_public_port_and_replay() -> R<()> {
    let net = qoin_consensus::rehearsal_id();
    assert!(open_network(net));
    let (dir_a, dir_b) = (temp("node-a")?, temp("node-b")?);

    // Node A mines three blocks and opens a real public port.
    let (a, node_a) = spawn_node(dir_a.clone(), net, 3)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let public_a = listener.local_addr()?.to_string();
    {
        let a = a.clone();
        thread::spawn(move || serve_public(listener, a));
    }
    let want = status(&a);
    assert_eq!(want[2], "3");

    // Mining rounds and local-only commands are refused to strangers.
    for cmd in [
        format!("template {} -", hex::encode([1u8; 32])),
        format!("seal {} {}", hex::encode(EMPTY), hex::encode(EMPTY)),
        format!("finish 00 {}", hex::encode(EMPTY)),
        "check-signature 00 00".into(),
    ] {
        assert_eq!(
            qoin_p2p::rpc(public_a.as_str(), &cmd).unwrap_err(),
            "not available on the public port"
        );
    }
    assert_eq!(qoin_p2p::rpc(public_a.as_str(), "status")?, want.join(" "));

    // Node B starts empty in its own data folder, with no shared receipts or
    // clock directory, and pulls A's chain over the public port.
    let (b, node_b) = spawn_node(dir_b.clone(), net, 0)?;
    assert_eq!(status(&b)[2], "0");
    pull(&public_a, &b)?;
    let got = status(&b);
    assert_eq!(got, want, "B must match A's tip, issuance and chainwork");
    for n in 0..3 {
        assert_eq!(
            ask(&b, format!("get {n}"), false),
            ask(&a, format!("get {n}"), false)
        );
    }
    // Equal work: following again changes nothing.
    pull(&public_a, &b)?;
    assert_eq!(status(&b), want);

    // Restart B from its own folder: same state and chainwork.
    drop(b);
    node_b.join().unwrap();
    let (b, node_b) = spawn_node(dir_b.clone(), net, 0)?;
    assert_eq!(status(&b), want);
    drop(b);
    node_b.join().unwrap();

    drop(a);
    let _ = node_a;
    fs::remove_dir_all(dir_a)?;
    fs::remove_dir_all(dir_b)?;
    Ok(())
}

#[test]
fn follower_rejects_other_networks_and_tampered_blocks() -> R<()> {
    let net = qoin_consensus::rehearsal_id();
    let (dir_a, dir_b) = (temp("src")?, temp("dst")?);
    let (a, _node_a) = spawn_node(dir_a.clone(), net, 1)?;
    let honest = status(&a).join(" ");
    let block = ask(&a, "get 0".into(), false).unwrap();
    let mut bytes = hex::decode(&block)?;
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    let forged = hex::encode(bytes);

    // A fake peer that claims A's chain but serves one corrupted block.
    let fake = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let fake_addr = fake.local_addr()?.to_string();
    {
        let (honest, forged) = (honest.clone(), forged.clone());
        thread::spawn(move || {
            for mut s in fake.incoming().flatten() {
                let Ok(line) = read(&mut s) else { continue };
                let reply = if line == "status" { honest.clone() } else { forged.clone() };
                let _ = send(s, &reply);
            }
        });
    }
    let (b, _node_b) = spawn_node(dir_b.clone(), net, 0)?;
    let err = pull(&fake_addr, &b).unwrap_err();
    assert!(err.starts_with("height 0:"), "{err}");
    assert_eq!(status(&b)[2], "0");
    assert!(fs::read_dir(&dir_b)?.flatten().all(|f| f.path().extension().is_none_or(|e| e != "blk")));

    // A node on another network is never followed.
    let dir_c = temp("other")?;
    let (c, _node_c) = spawn_node(dir_c.clone(), [9; 32], 0)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let public_c = listener.local_addr()?.to_string();
    thread::spawn(move || serve_public(listener, c));
    assert_eq!(pull(&public_c, &b).unwrap_err(), "different network");

    // And QTST and the mainnet candidate may not open public ports at all.
    assert!(!open_network(qtst()) && !open_network(mainnet_id()));
    for d in [dir_a, dir_b, dir_c] {
        fs::remove_dir_all(d)?;
    }
    Ok(())
}
