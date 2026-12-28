//! A node: keeps the chain, passes blocks, payments, offers and sealed jobs
//! between its links, and optionally mines and answers AI jobs.
use crate::{
    ai::{JobKey, Offer, Worker},
    ledger::{Added, Block, Check, Header, Ledger, LockInfo, Pow, Proof, Share, Tx},
    link::{ConnId, Endpoint, Event},
    now,
    pool::{Note, View},
    Hash, R,
};
use borsh::{BorshDeserialize, BorshSerialize};
use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

const BATCH: usize = 512 * 1024;
const MAX_OFFERS: usize = 256;
const MAX_JOBS: usize = 1024;
const JOB_TTL: Duration = Duration::from_secs(600);
const MAX_WAITING: usize = 8;
const MAX_RECEIPTS: usize = 1000;
const MAX_ASK: usize = 200;
const PAGE: usize = 8000;

#[derive(BorshSerialize, BorshDeserialize)]
pub enum Msg {
    /// Sent first on every link by full nodes: network, tip and total work.
    Tip {
        net: Hash,
        tip: Hash,
        work: u128,
    },
    GetBlocks(Vec<Hash>),
    Blocks(Vec<Block>),
    Pay(Tx),
    Offer(Box<Offer>),
    /// Work for the round after `parent`.
    Proof {
        parent: Hash,
        proof: Proof,
    },
    /// A job starts by asking the AI node for a key made for it alone.
    AskKey {
        worker: Hash,
        id: u64,
    },
    Key {
        id: u64,
        key: Box<JobKey>,
    },
    Job {
        worker: Hash,
        id: u64,
        blob: Vec<u8>,
    },
    Answer {
        id: u64,
        blob: Vec<u8>,
    },
    /// Light client questions, and their answers.
    AskLocks(Vec<Hash>),
    Locks {
        height: u64,
        issued: u64,
        info: Vec<LockInfo>,
    },
    /// One page of the private pool, from these places on. Wallets take all of
    /// it, so a node can't tell which notes they hold.
    AskPool {
        notes: u32,
        spent: u32,
    },
    Pool {
        tip: Hash,
        root: Hash,
        notes: Vec<Note>,
        spent: Vec<Hash>,
    },
    /// The newest block's header.
    AskTip,
    Newest(Option<Header>),
    /// Is this hash on the chain, and in which block?
    AskNote(Hash),
    Noted(Option<u64>),
    AskMiners,
    /// Public identities and how many blocks each has mined, most first.
    Miners(Vec<(Hash, u64)>),
    AskOffers,
    Offers(Vec<Offer>),
    Submit(Tx),
    Submitted(Result<(), String>),
    Error(String),
}
impl Msg {
    pub fn bytes(&self) -> Vec<u8> {
        borsh::to_vec(self).unwrap()
    }
}

struct Route {
    from: ConnId,
    id: u64,
    to: ConnId,
    at: Instant,
}
struct Core {
    ledger: Ledger,
    pow: Pow,
    file: Option<std::fs::File>,
    /// Links that belong to full nodes; blocks and payments are passed to these.
    peers: Vec<ConnId>,
    offers: HashMap<Hash, (Offer, Option<ConnId>)>,
    jobs: HashMap<u64, Route>,
    worker: Option<Worker>,
}
pub struct Node {
    core: Mutex<Core>,
    pub endpoint: Arc<Endpoint>,
    queue: Option<SyncSender<(ConnId, u64, crate::ai::Job)>>,
    waiting: Arc<AtomicUsize>,
    /// Receipts that should go on the chain.
    receipts: Arc<Mutex<Vec<Hash>>>,
    stop: AtomicBool,
}

fn load(path: &Path) -> R<(Ledger, std::fs::File)> {
    let mut ledger = Ledger::default();
    let raw = std::fs::read(path).unwrap_or_default();
    let (mut rest, mut good) = (&raw[..], 0);
    while let Some(b) = rest
        .get(..4)
        .and_then(|n| rest.get(4..4 + u32::from_be_bytes(n.try_into().unwrap()) as usize))
    {
        let block = borsh::from_slice(b).map_err(|_| "damaged block file")?;
        let _ = ledger.load(block);
        good += 4 + b.len();
        rest = &raw[good..];
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.set_len(good as u64).map_err(|e| e.to_string())?; // drop a half-written last block
    Ok((ledger, file))
}

impl Node {
    /// Run on an open endpoint. `dir` keeps the chain between runs.
    pub fn start(
        endpoint: Arc<Endpoint>,
        events: Receiver<Event>,
        dir: Option<&Path>,
        worker: Option<Worker>,
        peers: Vec<String>,
    ) -> R<Arc<Self>> {
        let (ledger, file) = match dir {
            Some(d) => load(&d.join("blocks.bin")).map(|(l, f)| (l, Some(f)))?,
            None => (Ledger::default(), None),
        };
        endpoint.tune(&ledger.tip());
        let (queue, jobs) = sync_channel(MAX_WAITING);
        let brain = worker
            .as_ref()
            .map(|w| (w.brain.clone(), w.model.clone(), w.signer()));
        let core = Core {
            ledger,
            pow: Pow::default(),
            file,
            peers: vec![],
            offers: HashMap::new(),
            jobs: HashMap::new(),
            worker,
        };
        let node = Arc::new(Self {
            core: Mutex::new(core),
            endpoint,
            queue: brain.is_some().then_some(queue),
            waiting: Arc::default(),
            receipts: Arc::default(),
            stop: AtomicBool::new(false),
        });
        if let Some((brain, model, signer)) = brain {
            let (ep, waiting) = (node.endpoint.clone(), node.waiting.clone());
            let receipts = node.receipts.clone();
            std::thread::spawn(move || {
                while let Ok((conn, id, job)) = jobs.recv() {
                    let job: crate::ai::Job = job;
                    let (blob, receipt) = job.reply(brain.answer(&job.prompt), &model, &signer);
                    drop(job); // and with it the last key that could open it
                    let mut r = receipts.lock().unwrap();
                    if r.len() < MAX_RECEIPTS {
                        r.extend(receipt);
                    }
                    drop(r);
                    ep.send(conn, &Msg::Answer { id, blob }.bytes());
                    waiting.fetch_sub(1, Ordering::Relaxed);
                }
            });
        }
        let n = node.clone();
        std::thread::spawn(move || n.run(events, peers));
        Ok(node)
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.endpoint.close();
    }
    pub fn status(&self) -> (u64, Hash, usize, usize) {
        let c = self.core.lock().unwrap();
        (
            c.ledger.len(),
            c.ledger.tip(),
            c.peers.len(),
            c.offers.len(),
        )
    }

    fn run(&self, events: Receiver<Event>, targets: Vec<String>) {
        let mut dialed: Vec<(String, Option<ConnId>)> =
            targets.into_iter().map(|t| (t, None)).collect();
        let mut chores = Instant::now();
        let mut offered: Option<Instant> = None;
        while !self.stop.load(Ordering::Relaxed) {
            if Instant::now() >= chores {
                chores = Instant::now() + Duration::from_secs(1);
                for d in dialed.iter_mut().filter(|d| d.1.is_none()) {
                    match self.endpoint.connect(&d.0) {
                        Ok(id) => d.1 = Some(id),
                        Err(e) => eprintln!("peer {}: {e}", d.0),
                    }
                }
                let mut c = self.core.lock().unwrap();
                c.offers
                    .retain(|_, o| o.0.time + crate::ai::OFFER_TTL >= now());
                c.jobs.retain(|_, j| j.at.elapsed() < JOB_TTL);
                if c.worker.is_some()
                    && offered.is_none_or(|t| t.elapsed() > Duration::from_secs(120))
                {
                    offered = Some(Instant::now());
                    if let Err(e) = self.offer(&mut c) {
                        eprintln!("could not make an AI offer: {e}");
                    }
                }
            }
            match events.recv_timeout(Duration::from_millis(200)) {
                Ok(Event::Up(id, server)) => {
                    let c = self.core.lock().unwrap();
                    if server.is_some() {
                        self.endpoint.send(id, &Self::tip(&c));
                    }
                }
                Ok(Event::Down(id)) => {
                    dialed
                        .iter_mut()
                        .filter(|d| d.1 == Some(id))
                        .for_each(|d| d.1 = None);
                    let mut c = self.core.lock().unwrap();
                    c.peers.retain(|p| *p != id);
                    c.jobs.retain(|_, j| j.from != id && j.to != id);
                    c.offers.retain(|_, o| o.1 != Some(id));
                }
                Ok(Event::Msg(id, m)) => {
                    let mut c = self.core.lock().unwrap();
                    let done = borsh::from_slice(&m)
                        .map_err(|_| "malformed message".into())
                        .and_then(|m| self.handle(&mut c, id, m));
                    if done.is_err() {
                        // The peer broke the rules (bad block, bad signature, garbage).
                        self.endpoint.drop_link(id);
                    }
                }
                Err(_) => {}
            }
        }
    }
    fn tip(c: &Core) -> Vec<u8> {
        Msg::Tip {
            net: crate::ledger::network(),
            tip: c.ledger.tip(),
            work: c.ledger.work(),
        }
        .bytes()
    }
    fn flood(&self, c: &Core, m: &Msg, not: Option<ConnId>) {
        let b = m.bytes();
        for p in c.peers.iter().filter(|p| Some(**p) != not) {
            self.endpoint.send(*p, &b);
        }
    }
    fn offer(&self, c: &mut Core) -> R<()> {
        let o = c.worker.as_ref().ok_or("no worker")?.offer()?;
        c.offers.insert(o.worker(), (o.clone(), None));
        self.flood(c, &Msg::Offer(Box::new(o)), None);
        Ok(())
    }
    /// An error here means the other side misbehaved, and ends the link.
    fn handle(&self, c: &mut Core, from: ConnId, m: Msg) -> R<()> {
        let reply = |m: Msg| {
            self.endpoint.send(from, &m.bytes());
        };
        match m {
            Msg::Tip { net, tip, work } => {
                if net != crate::ledger::network() {
                    return Err("another network".into());
                }
                if !c.peers.contains(&from) {
                    c.peers.push(from);
                    reply(borsh::from_slice(&Self::tip(c)).unwrap());
                    for (o, _) in c.offers.values() {
                        reply(Msg::Offer(Box::new(o.clone())));
                    }
                    for tx in c.ledger.pool() {
                        reply(Msg::Pay(tx.clone()));
                    }
                }
                if work > c.ledger.work() && tip != c.ledger.tip() {
                    reply(Msg::GetBlocks(c.ledger.locator()));
                }
            }
            Msg::GetBlocks(loc) => reply(Msg::Blocks(c.ledger.after(&loc, BATCH))),
            Msg::Blocks(bs) => {
                let (mut news, mut more) = (false, None);
                for b in bs {
                    let id = b.header.id();
                    match self.take(c, b)? {
                        Added::Tip => (news, more) = (true, Some(Some(id))),
                        Added::Side => more = Some(Some(id)),
                        Added::Orphan => {
                            more = Some(None);
                            break;
                        }
                        Added::Known => {}
                    }
                }
                // Keep going from the last new block, also along a branch that isn't best yet.
                if let Some(last) = more {
                    reply(Msg::GetBlocks(
                        last.into_iter().chain(c.ledger.locator()).collect(),
                    ));
                }
                if news {
                    self.endpoint.tune(&c.ledger.tip());
                    self.flood(c, &borsh::from_slice(&Self::tip(c)).unwrap(), None);
                }
            }
            Msg::Pay(tx) => {
                // Refusals can be honest (we may be a block behind), so they don't end the link.
                if c.ledger.submit(tx.clone()) == Ok(true) {
                    self.flood(c, &Msg::Pay(tx), Some(from));
                }
            }
            Msg::Offer(o) => {
                let w = o.worker();
                let old = c.offers.get(&w).map(|x| x.0.time);
                if old.is_some_and(|t| t >= o.time)
                    || (old.is_none() && c.offers.len() >= MAX_OFFERS)
                    || o.time + crate::ai::OFFER_TTL < now()
                {
                    return Ok(());
                }
                o.check()?;
                self.flood(c, &Msg::Offer(o.clone()), Some(from));
                c.offers.insert(w, (*o, Some(from)));
            }
            Msg::Proof { parent, proof } => {
                self.prove(c, parent, proof, Some(from))?;
            }
            Msg::AskKey { worker, id } => {
                if let Some((_, None)) = c.offers.get(&worker) {
                    let key = c.worker.as_mut().ok_or("no worker")?.job_key();
                    reply(match key {
                        Ok(k) => Msg::Key {
                            id,
                            key: Box::new(k),
                        },
                        Err(e) => Msg::Error(e),
                    });
                } else {
                    self.pass_on(c, from, worker, id, |id| Msg::AskKey { worker, id });
                }
            }
            Msg::Key { id, key } => {
                if let Some(j) = Self::back(c, from, id) {
                    self.endpoint
                        .send(j.from, &Msg::Key { id: j.id, key }.bytes());
                }
            }
            Msg::Job { worker, id, blob } => self.job(c, from, worker, id, blob),
            Msg::Answer { id, blob } => {
                if let Some(j) = Self::back(c, from, id) {
                    self.endpoint
                        .send(j.from, &Msg::Answer { id: j.id, blob }.bytes());
                }
            }
            Msg::AskTip => reply(Msg::Newest(c.ledger.header().cloned())),
            Msg::AskNote(n) => reply(Msg::Noted(c.ledger.state().noted(&n))),
            Msg::AskLocks(ls) => {
                if ls.len() > MAX_ASK {
                    return Err("too many locks".into());
                }
                let s = c.ledger.state();
                reply(Msg::Locks {
                    height: c.ledger.len(),
                    issued: s.issued(),
                    info: ls.iter().map(|l| s.info(l)).collect(),
                });
            }
            Msg::AskPool { notes, spent } => {
                let p = c.ledger.state().pool();
                fn page<T: Clone>(v: &[T], from: u32) -> Vec<T> {
                    v.iter().skip(from as usize).take(PAGE).cloned().collect()
                }
                reply(Msg::Pool {
                    tip: c.ledger.tip(),
                    root: p.root(),
                    notes: page(&p.notes, notes),
                    spent: page(&p.spent_list, spent),
                });
            }
            Msg::AskMiners => {
                let mut v: Vec<_> = c.ledger.state().miners().iter().collect();
                v.sort_by_key(|m| std::cmp::Reverse(*m.1));
                reply(Msg::Miners(
                    v.into_iter().take(MAX_ASK).map(|(m, n)| (*m, *n)).collect(),
                ));
            }
            Msg::AskOffers => reply(Msg::Offers(
                c.offers.values().map(|o| o.0.clone()).take(50).collect(),
            )),
            Msg::Submit(tx) => {
                let r = c.ledger.submit(tx.clone());
                if r == Ok(true) {
                    self.flood(c, &Msg::Pay(tx), None);
                }
                reply(Msg::Submitted(r.map(|_| ())));
            }
            _ => {}
        }
        Ok(())
    }
    /// Check a proof, keep it for the next block and tell the others.
    fn prove(&self, c: &mut Core, parent: Hash, proof: Proof, from: Option<ConnId>) -> R<()> {
        if c.ledger.prove(parent, proof, &mut c.pow)? {
            self.flood(c, &Msg::Proof { parent, proof }, from);
        }
        Ok(())
    }
    /// The asker behind a relayed question, if the answer comes from the right side.
    fn back(c: &mut Core, from: ConnId, id: u64) -> Option<Route> {
        if c.jobs.get(&id)?.to != from {
            return None;
        }
        c.jobs.remove(&id)
    }
    fn job(&self, c: &mut Core, from: ConnId, worker: Hash, id: u64, blob: Vec<u8>) {
        let refuse = |e: &str| {
            self.endpoint.send(from, &Msg::Error(e.into()).bytes());
        };
        match c.offers.get(&worker) {
            Some((_, None)) => {
                // It's ours. Payment is checked and passed on before any work happens.
                let Core {
                    worker: Some(w),
                    ledger,
                    ..
                } = c
                else {
                    return;
                };
                let Ok(job) = w.open(&blob) else {
                    return refuse("the AI node couldn't open this job");
                };
                let (model, signer) = (w.model.clone(), w.signer());
                let waiting = self.waiting.load(Ordering::Relaxed);
                let checked = w.paid(job.payment.as_ref()).and_then(|()| {
                    if waiting >= MAX_WAITING {
                        return Err("busy, nothing was charged, try again later".to_string());
                    }
                    let Some(tx) = job.payment.clone().filter(|_| w.price > 0) else {
                        return Ok(None);
                    };
                    match ledger.submit(tx.clone())? {
                        true => Ok(Some(tx)),
                        false => Err("this payment was already used".into()),
                    }
                });
                match (checked, &self.queue) {
                    (Ok(tx), Some(q)) => {
                        if let Some(tx) = tx {
                            self.flood(c, &Msg::Pay(tx), None);
                        }
                        // Only this thread adds jobs, so there is room for one more.
                        self.waiting.fetch_add(1, Ordering::Relaxed);
                        let _ = q.try_send((from, id, job));
                    }
                    (r, _) => {
                        let e = r.err().unwrap_or_else(|| "no AI here".into());
                        let (blob, _) = job.reply(Err(e), &model, &signer);
                        self.endpoint.send(from, &Msg::Answer { id, blob }.bytes());
                    }
                }
            }
            _ => self.pass_on(c, from, worker, id, |id| Msg::Job { worker, id, blob }),
        }
    }
    /// Hand a question to the next node on the way to `worker`.
    fn pass_on(
        &self,
        c: &mut Core,
        from: ConnId,
        worker: Hash,
        id: u64,
        ask: impl FnOnce(u64) -> Msg,
    ) {
        let refuse = |e: &str| {
            self.endpoint.send(from, &Msg::Error(e.into()).bytes());
        };
        let Some(&(_, Some(to))) = c.offers.get(&worker) else {
            return refuse("no such AI node");
        };
        if to == from || c.jobs.len() >= MAX_JOBS {
            return refuse("can't pass this job on right now");
        }
        // A new number for the next hop, so the worker can't match it to the asker's.
        let mine = crate::ai::job_id();
        c.jobs.insert(
            mine,
            Route {
                from,
                id,
                to,
                at: Instant::now(),
            },
        );
        if !self.endpoint.send(to, &ask(mine).bytes()) {
            c.jobs.remove(&mine);
            refuse("the way to that AI node is down");
        }
    }
    fn take(&self, c: &mut Core, b: Block) -> R<Added> {
        let r = c.ledger.add(b.clone(), &mut c.pow, now())?;
        if matches!(r, Added::Tip | Added::Side) {
            if let Some(f) = &mut c.file {
                let raw = borsh::to_vec(&b).unwrap();
                let rec = [&(raw.len() as u32).to_be_bytes()[..], &raw].concat();
                if let Err(e) = f.write_all(&rec).and_then(|()| f.sync_data()) {
                    eprintln!("could not save a block: {e}");
                }
            }
        }
        if r == Added::Side {
            // It came second, but the work was real: pay it as a share. This
            // does nothing if it belongs to an older round.
            self.prove(c, b.header.prev, Proof::Share(Share::from(&b.header)), None)?;
        }
        Ok(r)
    }
    /// Mine to a lock until the node stops. See `work`.
    pub fn mine(self: &Arc<Self>, miner: Hash, signer: qoin_crypto::Secret) -> R<()> {
        self.work(Some((miner, signer)), None)
    }
    /// Mine, check tapes as an Icelinker, or both, each paid to its own lock.
    /// Blocks are signed with the node's public identity. One thread and
    /// RandomX light mode. A node that does both tries 80% to mine and 20% to
    /// check, and an AI node stops checking while it has prompts to answer.
    pub fn work(
        self: &Arc<Self>,
        mine: Option<(Hash, qoin_crypto::Secret)>,
        check: Option<Hash>,
    ) -> R<()> {
        let mine = match mine {
            Some((lock, signer)) => {
                let by = crate::identity(&qoin_crypto::public(qoin_crypto::ML, &signer)?);
                Some((lock, by, signer))
            }
            None => None,
        };
        let node = self.clone();
        std::thread::spawn(move || {
            if let Err(e) = node.working(mine, check) {
                eprintln!("mining and checking stopped: {e}");
            }
        });
        Ok(())
    }
    fn working(
        &self,
        mine: Option<(Hash, Hash, qoin_crypto::Secret)>,
        check: Option<Hash>,
    ) -> R<()> {
        let mut pow = Pow::default();
        while !self.stop.load(Ordering::Relaxed) {
            let (mut block, round) = {
                let c = self.core.lock().unwrap();
                let block = mine
                    .as_ref()
                    .map(|(lock, by, _)| c.ledger.template(*lock, *by, now()));
                let round = c.ledger.round(c.ledger.tip()).ok_or("no tip")?;
                (block, round)
            };
            if let Some(b) = &mut block {
                b.header.nonce = crate::ai::job_id();
            }
            let mut tape = check.filter(|_| round.tape.is_some()).map(|owner| Check {
                owner,
                note: self.receipt(),
                nonce: crate::ai::job_id(),
            });
            let mut turn = 0u32;
            let since = Instant::now();
            // Look again now and then, for new payments, proofs and a current clock.
            while since.elapsed() < Duration::from_secs(5) && !self.stop.load(Ordering::Relaxed) {
                turn += 1;
                let checking = tape.is_some() && (block.is_none() || turn.is_multiple_of(5));
                if checking {
                    let k = tape.as_mut().expect("just looked");
                    if self.waiting.load(Ordering::Relaxed) > 0 {
                        std::thread::sleep(Duration::from_millis(20));
                    } else {
                        k.nonce = k.nonce.wrapping_add(1);
                        if round.draw(&pow.check(&round, k)?).is_some() {
                            let mut c = self.core.lock().unwrap();
                            self.prove(&mut c, round.parent, Proof::Check(*k), None)?;
                            k.note = self.receipt_from(&c);
                        }
                    }
                } else if let Some(b) = &mut block {
                    b.header.nonce = b.header.nonce.wrapping_add(1);
                    let digest = pow.digest(&b.header)?;
                    if digest <= b.header.target {
                        b.sign(&mine.as_ref().expect("we have a template").2)?;
                        let mut c = self.core.lock().unwrap();
                        if matches!(self.take(&mut c, b.clone()), Ok(Added::Tip)) {
                            self.endpoint.tune(&b.header.id());
                            self.flood(&c, &Msg::Blocks(vec![b.clone()]), None);
                        }
                        break;
                    }
                    if round.draw(&digest).is_some() {
                        let mut c = self.core.lock().unwrap();
                        let share = Proof::Share(Share::from(&b.header));
                        self.prove(&mut c, round.parent, share, None)?;
                    }
                } else {
                    std::thread::sleep(Duration::from_millis(200));
                }
                if self.core.lock().unwrap().ledger.tip() != round.parent {
                    break;
                }
            }
        }
        Ok(())
    }
    /// The next AI receipt that isn't on the chain yet, or zeros.
    fn receipt(&self) -> Hash {
        self.receipt_from(&self.core.lock().unwrap())
    }
    fn receipt_from(&self, c: &Core) -> Hash {
        let mut r = self.receipts.lock().unwrap();
        r.retain(|x| c.ledger.state().noted(x).is_none());
        // Take turns, so that one lost proof doesn't hold up the rest.
        if !r.is_empty() {
            r.rotate_left(1);
        }
        r.last().copied().unwrap_or_default()
    }
}

/// A light client: one link to one node.
pub struct Client {
    endpoint: Arc<Endpoint>,
    events: Receiver<Event>,
    conn: ConnId,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.endpoint.close();
    }
}
impl Client {
    pub fn connect(target: &str) -> R<Self> {
        let bind = if target.starts_with('[') {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let (endpoint, events) = Endpoint::open(bind, crate::seal::Identity::generate(), false)?;
        let conn = endpoint.connect(target)?;
        let c = Self {
            endpoint,
            events,
            conn,
        };
        match c.events.recv_timeout(Duration::from_secs(10)) {
            Ok(Event::Up(..)) => Ok(c),
            _ => Err("the node didn't answer, or its key doesn't match the address".into()),
        }
    }
    fn call<T>(&self, m: &Msg, wait: Duration, want: impl Fn(Msg) -> Option<R<T>>) -> R<T> {
        self.endpoint.send(self.conn, &m.bytes());
        let end = Instant::now() + wait;
        loop {
            match self
                .events
                .recv_timeout(end.saturating_duration_since(Instant::now()))
            {
                Ok(Event::Msg(_, b)) => {
                    match borsh::from_slice(&b).map_err(|_| "malformed answer")? {
                        Msg::Error(e) => return Err(e),
                        m => {
                            if let Some(r) = want(m) {
                                return r;
                            }
                        }
                    }
                }
                Ok(Event::Down(_)) => return Err("the link was lost".into()),
                Ok(_) => {}
                Err(_) => return Err("no answer in time".into()),
            }
        }
    }
    pub fn locks(&self, ls: &[Hash]) -> R<(u64, u64, Vec<LockInfo>)> {
        let mut all = (0, 0, vec![]);
        for part in ls.chunks(MAX_ASK).chain(ls.is_empty().then_some(&[][..])) {
            let (h, i, v) = self.call(
                &Msg::AskLocks(part.to_vec()),
                Duration::from_secs(20),
                |m| match m {
                    Msg::Locks {
                        height,
                        issued,
                        info,
                    } => Some(Ok((height, issued, info))),
                    _ => None,
                },
            )?;
            if v.len() != part.len() {
                return Err("the node gave a wrong answer".into());
            }
            (all.0, all.1) = (h, i);
            all.2.extend(v);
        }
        Ok(all)
    }
    /// The whole private pool, checked against its root.
    pub fn pool(&self) -> R<View> {
        'again: for _ in 0..5 {
            let (mut notes, mut spent, mut at) = (vec![], vec![], None);
            loop {
                let ask = Msg::AskPool {
                    notes: notes.len() as u32,
                    spent: spent.len() as u32,
                };
                let (tip, root, n, s) = self.call(&ask, Duration::from_secs(60), |m| match m {
                    Msg::Pool {
                        tip,
                        root,
                        notes,
                        spent,
                    } => Some(Ok((tip, root, notes, spent))),
                    _ => None,
                })?;
                if *at.get_or_insert(tip) != tip {
                    continue 'again; // a new block came in between
                }
                let more = n.len() == PAGE || s.len() == PAGE;
                notes.extend(n);
                spent.extend(s);
                if !more {
                    return View::new(notes, spent, &root);
                }
            }
        }
        Err("the chain keeps moving, try again".into())
    }
    pub fn miners(&self) -> R<Vec<(Hash, u64)>> {
        self.call(&Msg::AskMiners, Duration::from_secs(20), |m| match m {
            Msg::Miners(v) => Some(Ok(v)),
            _ => None,
        })
    }
    pub fn submit(&self, tx: &Tx) -> R<()> {
        self.call(
            &Msg::Submit(tx.clone()),
            Duration::from_secs(60),
            |m| match m {
                Msg::Submitted(r) => Some(r),
                _ => None,
            },
        )
    }
    pub fn offers(&self) -> R<Vec<Offer>> {
        let v = self.call(&Msg::AskOffers, Duration::from_secs(20), |m| match m {
            Msg::Offers(v) => Some(Ok(v)),
            _ => None,
        })?;
        Ok(v.into_iter().filter(|o| o.check().is_ok()).collect())
    }
    pub fn newest(&self) -> R<Option<Header>> {
        self.call(&Msg::AskTip, Duration::from_secs(20), |m| match m {
            Msg::Newest(h) => Some(Ok(h)),
            _ => None,
        })
    }
    /// The block that holds an AI receipt, as this node sees it.
    pub fn noted(&self, note: Hash) -> R<Option<u64>> {
        self.call(&Msg::AskNote(note), Duration::from_secs(20), |m| match m {
            Msg::Noted(h) => Some(Ok(h)),
            _ => None,
        })
    }
    /// A key for one job. `ai::ask` checks that it is really the AI node's.
    pub fn job_key(&self, worker: Hash) -> R<JobKey> {
        let id = crate::ai::job_id();
        self.call(
            &Msg::AskKey { worker, id },
            Duration::from_secs(30),
            |m| match m {
                Msg::Key { id: i, key } if i == id => Some(Ok(*key)),
                _ => None,
            },
        )
    }
    /// The answer and its receipt.
    pub fn ask(&self, worker: Hash, p: &crate::ai::Pending) -> R<(String, Hash)> {
        let id = crate::ai::job_id();
        self.call(
            &Msg::Job {
                worker,
                id,
                blob: p.blob.clone(),
            },
            Duration::from_secs(320),
            |m| match m {
                Msg::Answer { id: i, blob } if i == id => Some(p.finish(&blob)),
                _ => None,
            },
        )
    }
}
