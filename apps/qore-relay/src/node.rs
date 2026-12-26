//! The node: answers phones, floods to peers.
use crate::{
    levin::{self, Fields, Frame},
    message::{Hash, Message, Refusal},
    pool::{Added, Header, Pool},
};
use std::{
    collections::{HashMap, HashSet},
    hash::{BuildHasher, Hasher},
    io::{self, ErrorKind},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs},
    sync::{mpsc, Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Only nodes and apps of this network talk to each other. A coin's node that
/// connects by mistake is dropped at the handshake.
pub const NETWORK: [u8; 16] = *b"QORE-FROZEN-MSG1";
const PROTOCOL: u32 = 1;
const PEER: u8 = 1;

const CONNECTIONS: usize = 512;
const PER_ADDRESS: usize = 32;
/// Frames one connection may send a minute, and messages one address may add.
const FRAMES: u32 = 600;
const MESSAGES: u32 = 3000;
/// Phones send TIMED_SYNC well within this.
const QUIET: Duration = Duration::from_secs(360);
const KEEP_ALIVE: Duration = Duration::from_secs(90);
const REDIAL: Duration = Duration::from_secs(20);
const SCAN_MAX: usize = 1000;
const FETCH_MAX: usize = 64;
/// Messages offered at once when two nodes meet, and their total size.
const OFFER: usize = 256;
const OFFER_BYTES: usize = 1024 * 1024;
/// Frames waiting for a slow reader before it is dropped.
const BACKLOG: usize = 256;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}
/// Good enough to tell nodes and stores apart. Not for keys; the relay has none.
pub fn random_u64() -> u64 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
    h.finish()
}

/// One end that is told about new messages as they arrive.
struct Listener {
    out: mpsc::SyncSender<Frame>,
    socket: TcpStream,
    /// Peers get whole messages. Phones get headers and fetch their own.
    whole: bool,
}

struct Shared {
    pool: Mutex<Pool>,
    listeners: Mutex<HashMap<u64, Listener>>,
    open: Mutex<HashMap<IpAddr, usize>>,
    added: Mutex<HashMap<IpAddr, (Instant, u32)>>,
    nonce: u64,
}

#[derive(Clone)]
pub struct Node(Arc<Shared>);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn invalid(why: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, why)
}

/// One home usually holds a whole IPv6 /64.
fn visitor(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(a) => {
            let mut s = a.segments();
            s[4..].fill(0);
            IpAddr::from(s)
        }
        v4 => v4,
    }
}

pub fn hello(peer: bool, nonce: u64) -> Vec<u8> {
    let mut b = NETWORK.to_vec();
    b.extend(PROTOCOL.to_le_bytes());
    b.push(if peer { PEER } else { 0 });
    b.extend(nonce.to_le_bytes());
    b
}
/// Returns whether the other side is a node, and its nonce.
fn read_hello(f: &mut Fields) -> Option<(bool, u64)> {
    let same = f.take(16)? == NETWORK && f.u32()? == PROTOCOL;
    let peer = f.u8()? & PEER != 0;
    let nonce = f.u64()?;
    same.then_some((peer, nonce))
}
pub fn list(messages: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![];
    for m in messages {
        b.extend((m.len() as u32).to_le_bytes());
        b.extend(m);
    }
    b
}
pub fn unlist(b: &[u8]) -> Option<Vec<&[u8]>> {
    let mut f = Fields(b);
    let mut all = vec![];
    while !f.0.is_empty() {
        let n = f.u32()? as usize;
        all.push(f.take(n)?);
    }
    Some(all)
}

impl Node {
    pub fn new(pool: Pool) -> Self {
        Self(Arc::new(Shared {
            pool: Mutex::new(pool),
            listeners: Mutex::default(),
            open: Mutex::default(),
            added: Mutex::default(),
            nonce: random_u64(),
        }))
    }

    pub fn held(&self) -> usize {
        lock(&self.0.pool).len()
    }

    /// Accepts connections until the listener fails. Runs forever.
    pub fn serve(&self, server: TcpListener) {
        let node = self.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_secs(30));
            lock(&node.0.pool).expire(now());
            lock(&node.0.added).retain(|_, (since, _)| since.elapsed() < Duration::from_secs(60));
        });
        for socket in server.incoming().flatten() {
            let Ok(from) = socket.peer_addr() else { continue };
            let ip = visitor(from.ip());
            {
                let mut open = lock(&self.0.open);
                let all: usize = open.values().sum();
                let mine = open.entry(ip).or_default();
                if all >= CONNECTIONS || *mine >= PER_ADDRESS {
                    if *mine == 0 {
                        open.remove(&ip);
                    }
                    continue;
                }
                *mine += 1;
            }
            let node = self.clone();
            thread::spawn(move || {
                // Never log who connected or what they asked for.
                let _ = node.talk(socket, Some(ip), None);
                let mut open = lock(&node.0.open);
                if let Some(n) = open.get_mut(&ip) {
                    *n -= 1;
                    if *n == 0 {
                        open.remove(&ip);
                    }
                }
            });
        }
    }

    /// Keeps a link to another node, forever.
    pub fn follow(&self, peer: String) {
        let node = self.clone();
        thread::spawn(move || {
            // How far into the peer's pool we have read, and which pool that was.
            let mut place = (0, 0);
            loop {
                match node.dial(&peer, &mut place) {
                    Err(e) if e.kind() == ErrorKind::AddrInUse => return, // that's us
                    _ => thread::sleep(REDIAL),
                }
            }
        });
    }

    fn dial(&self, peer: &str, place: &mut (u64, u64)) -> io::Result<()> {
        let at: SocketAddr = peer.to_socket_addrs()?.next().ok_or(ErrorKind::AddrNotAvailable)?;
        let socket = TcpStream::connect_timeout(&at, Duration::from_secs(10))?;
        socket.set_read_timeout(Some(Duration::from_secs(30)))?;
        socket.set_write_timeout(Some(Duration::from_secs(30)))?;
        let mut client = Client::over(socket.try_clone()?, true, self.0.nonce)?;
        if place.0 != client.epoch {
            *place = (client.epoch, 0);
        }
        // From here the peer floods to us. Take what it already had, then
        // offer what it lacks.
        let mut theirs = HashSet::new();
        loop {
            let (headers, more) = client.scan(place.1, SCAN_MAX as u16)?;
            let Some(last) = headers.last() else { break };
            let after = last.seq;
            theirs.extend(headers.iter().map(|h| h.id));
            let wanted: Vec<Hash> = headers.iter().map(|h| h.id).filter(|id| !lock(&self.0.pool).knows(id)).collect();
            for ids in wanted.chunks(FETCH_MAX) {
                let mut left = ids.to_vec();
                while !left.is_empty() {
                    let got = client.fetch(&left)?;
                    if got.is_empty() {
                        break; // the rest expired
                    }
                    for m in got {
                        left.retain(|id| *id != m.id());
                        self.take_in(&m, None)?;
                    }
                }
            }
            place.1 = after;
            if !more {
                break;
            }
        }
        let mut mine = 0;
        loop {
            let headers = lock(&self.0.pool).after(mine, OFFER, now());
            if headers.is_empty() {
                break;
            }
            let (mut batch, mut size, mut end) = (vec![], 0, mine);
            for h in headers {
                if size > OFFER_BYTES {
                    break;
                }
                end = h.seq;
                if !theirs.contains(&h.id) {
                    let bytes = lock(&self.0.pool).get(&h.id, now());
                    batch.extend(bytes);
                    size += h.size as usize;
                }
            }
            if !batch.is_empty() && client.ask(levin::NEW_MESSAGES, list(&batch))?.contains(&STATUS_BUSY) {
                thread::sleep(Duration::from_secs(20)); // then offer the same again
                continue;
            }
            mine = end;
        }
        for frame in client.waiting.drain(..) {
            self.take_all(&frame.body, None)?;
        }
        self.talk(socket, None, Some(mine))
    }

    /// Runs one connection until it ends. `from` is None for links this node
    /// opened itself, which skip the greeting and the limits; `mine` is then
    /// how far into this node's own pool the peer has been sent.
    fn talk(&self, socket: TcpStream, from: Option<IpAddr>, mine: Option<u64>) -> io::Result<()> {
        socket.set_read_timeout(Some(if from.is_some() { Duration::from_secs(15) } else { QUIET }))?;
        socket.set_write_timeout(Some(Duration::from_secs(30)))?;
        let _ = socket.set_nodelay(true);
        let key = random_u64();
        let (out, frames) = mpsc::sync_channel::<Frame>(BACKLOG);
        let mut writer = socket.try_clone()?;
        thread::spawn(move || {
            loop {
                let f = match frames.recv_timeout(KEEP_ALIVE) {
                    Ok(f) => f,
                    // The side that opened the link keeps it open.
                    Err(mpsc::RecvTimeoutError::Timeout) if from.is_none() => Frame::request(levin::TIMED_SYNC, vec![]),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                if f.write(&mut writer).is_err() {
                    break;
                }
            }
            let _ = writer.shutdown(std::net::Shutdown::Both);
        });
        if let Some(mine) = mine {
            self.listen(key, &out, &socket, true)?;
            // Anything that arrived between the last read and listening.
            for h in lock(&self.0.pool).after(mine, usize::MAX, now()) {
                let bytes = lock(&self.0.pool).get(&h.id, now());
                if let Some(b) = bytes {
                    let _ = out.send(Frame::notify(levin::NEW_MESSAGES, list(&[b])));
                }
            }
        }
        let result = self.read_all(&socket, from, key, &out);
        lock(&self.0.listeners).remove(&key);
        let _ = socket.shutdown(std::net::Shutdown::Read);
        result
    }

    fn listen(&self, key: u64, out: &mpsc::SyncSender<Frame>, socket: &TcpStream, whole: bool) -> io::Result<()> {
        let l = Listener { out: out.clone(), socket: socket.try_clone()?, whole };
        lock(&self.0.listeners).insert(key, l);
        Ok(())
    }

    fn read_all(&self, socket: &TcpStream, from: Option<IpAddr>, key: u64, out: &mpsc::SyncSender<Frame>) -> io::Result<()> {
        let mut greeted = from.is_none();
        let (mut since, mut count) = (Instant::now(), 0u32);
        loop {
            let f = Frame::read(socket)?;
            if since.elapsed() > Duration::from_secs(60) {
                (since, count) = (Instant::now(), 0);
            }
            count += 1;
            if from.is_some() && count > FRAMES {
                return Err(invalid("too many frames"));
            }
            if f.is_reply {
                continue; // a late answer to our own keep-alive
            }
            let mut b = Fields(&f.body);
            let bad = || invalid("bad request");
            let answer = match f.command {
                levin::HANDSHAKE if !greeted => {
                    let (peer, nonce) = read_hello(&mut b).ok_or_else(bad)?;
                    greeted = true;
                    socket.set_read_timeout(Some(QUIET))?;
                    if peer && nonce != self.0.nonce {
                        self.listen(key, out, socket, true)?;
                    }
                    let mut r = hello(true, self.0.nonce);
                    let pool = lock(&self.0.pool);
                    r.extend(pool.epoch.to_le_bytes());
                    r.extend(pool.head().to_le_bytes());
                    r
                }
                _ if !greeted => return Err(invalid("no handshake")),
                levin::TIMED_SYNC => lock(&self.0.pool).head().to_le_bytes().to_vec(),
                levin::NEW_MESSAGES => {
                    let status = self.take_all(&f.body, from.map(|ip| (ip, key)))?;
                    if !f.wants_reply && status.contains(&STATUS_BUSY) {
                        // The sender wouldn't learn that it was dropped. Hanging up makes it meet us again.
                        return Err(invalid("too many messages"));
                    }
                    status
                }
                levin::SCAN => {
                    let (after, max) = (b.u64().ok_or_else(bad)?, b.u16().ok_or_else(bad)?);
                    let max = (max as usize).clamp(1, SCAN_MAX);
                    let mut found = lock(&self.0.pool).after(after, max + 1, now());
                    let more = found.len() > max;
                    found.truncate(max);
                    let mut r = vec![more as u8];
                    found.iter().for_each(|h| r.extend(h.bytes()));
                    r
                }
                levin::FETCH => {
                    if f.body.len() % 32 != 0 || f.body.len() > 32 * FETCH_MAX {
                        return Err(bad());
                    }
                    let mut r: Vec<Vec<u8>> = vec![];
                    let mut size = 0;
                    for id in f.body.chunks_exact(32) {
                        let found = lock(&self.0.pool).get(id.try_into().unwrap(), now());
                        if let Some(m) = found {
                            size += m.len() + 4;
                            if size > levin::LIMIT {
                                break; // the asker sees which came, and asks again
                            }
                            r.push(m);
                        }
                    }
                    list(&r)
                }
                levin::SUBSCRIBE => {
                    self.listen(key, out, socket, false)?;
                    vec![]
                }
                _ => return Err(bad()),
            };
            if f.wants_reply && out.try_send(Frame::reply(f.command, answer)).is_err() {
                return Err(invalid("reads too slowly"));
            }
        }
    }

    /// Adds a list of messages; returns one status byte for each.
    fn take_all(&self, body: &[u8], from: Option<(IpAddr, u64)>) -> io::Result<Vec<u8>> {
        let mut status = vec![];
        for b in unlist(body).ok_or_else(|| invalid("bad list"))? {
            let m = Message::parse(b).ok_or_else(|| invalid("bad message"))?;
            if let Some((ip, _)) = from {
                let mut added = lock(&self.0.added);
                let n = added.entry(ip).or_insert((Instant::now(), 0));
                if n.0.elapsed() > Duration::from_secs(60) {
                    *n = (Instant::now(), 0);
                }
                n.1 += 1;
                if n.1 > MESSAGES {
                    status.push(STATUS_BUSY);
                    continue;
                }
            }
            status.push(match self.take_in(&m, from.map(|f| f.1))? {
                Added::New(_) | Added::Known => STATUS_OK,
                Added::Refused(Refusal::Bad) => STATUS_BAD,
                Added::Refused(Refusal::Expired) => STATUS_EXPIRED,
                Added::Refused(Refusal::TooLong) => STATUS_TOO_LONG,
                Added::Refused(Refusal::LittleWork) => STATUS_LITTLE_WORK,
                Added::Full => STATUS_FULL,
            });
        }
        Ok(status)
    }

    fn take_in(&self, m: &Message, source: Option<u64>) -> io::Result<Added> {
        let (added, header) = {
            let mut pool = lock(&self.0.pool);
            let added = pool.add(m, now())?;
            let header = if let Added::New(seq) = added { pool.header(seq).cloned() } else { None };
            (added, header)
        };
        if let Some(h) = header {
            let (whole, short) = (list(&[m.bytes()]), h.bytes());
            lock(&self.0.listeners).retain(|key, l| {
                if l.whole && Some(*key) == source {
                    return true;
                }
                let f = if l.whole { Frame::notify(levin::NEW_MESSAGES, whole.clone()) } else { Frame::notify(levin::NEW_HEADERS, short.clone()) };
                let kept = l.out.try_send(f).is_ok();
                if !kept {
                    // It reconnects and scans from where it was, so nothing is lost.
                    let _ = l.socket.shutdown(std::net::Shutdown::Both);
                }
                kept
            });
        }
        Ok(added)
    }
}

pub const STATUS_OK: u8 = 0;
pub const STATUS_BAD: u8 = 1;
pub const STATUS_EXPIRED: u8 = 2;
pub const STATUS_TOO_LONG: u8 = 3;
pub const STATUS_LITTLE_WORK: u8 = 4;
pub const STATUS_FULL: u8 = 5;
pub const STATUS_BUSY: u8 = 6;

/// The asking side: used between nodes, by the tests and by `qore-relay status`.
pub struct Client {
    socket: TcpStream,
    /// Notices that arrived while waiting for an answer.
    pub waiting: Vec<Frame>,
    pub epoch: u64,
    pub head: u64,
}
impl Client {
    pub fn connect(at: impl ToSocketAddrs) -> io::Result<Self> {
        let socket = TcpStream::connect(at)?;
        socket.set_read_timeout(Some(Duration::from_secs(30)))?;
        Self::over(socket, false, 0)
    }
    fn over(socket: TcpStream, peer: bool, nonce: u64) -> io::Result<Self> {
        let mut c = Self { socket, waiting: vec![], epoch: 0, head: 0 };
        let r = c.ask(levin::HANDSHAKE, hello(peer, nonce))?;
        let mut f = Fields(&r);
        let (_, theirs) = read_hello(&mut f).ok_or_else(|| invalid("another network"))?;
        if peer && theirs == nonce {
            return Err(ErrorKind::AddrInUse.into());
        }
        (c.epoch, c.head) = f.u64().zip(f.u64()).ok_or_else(|| invalid("short handshake"))?;
        Ok(c)
    }
    pub fn ask(&mut self, command: u32, body: Vec<u8>) -> io::Result<Vec<u8>> {
        Frame::request(command, body).write(&mut self.socket)?;
        loop {
            let f = Frame::read(&self.socket)?;
            if f.is_reply && f.command == command {
                return Ok(f.body);
            }
            self.waiting.push(f);
        }
    }
    pub fn send(&mut self, m: &Message) -> io::Result<u8> {
        self.ask(levin::NEW_MESSAGES, list(&[m.bytes()]))?.first().copied().ok_or_else(|| invalid("no status"))
    }
    pub fn scan(&mut self, after: u64, max: u16) -> io::Result<(Vec<Header>, bool)> {
        let r = self.ask(levin::SCAN, [&after.to_le_bytes()[..], &max.to_le_bytes()].concat())?;
        let mut f = Fields(&r);
        let more = f.u8().ok_or_else(|| invalid("short scan"))? == 1;
        let mut all = vec![];
        while !f.0.is_empty() {
            all.push(read_header(&mut f).ok_or_else(|| invalid("short header"))?);
        }
        Ok((all, more))
    }
    pub fn fetch(&mut self, ids: &[Hash]) -> io::Result<Vec<Message>> {
        let r = self.ask(levin::FETCH, ids.concat())?;
        unlist(&r).and_then(|l| l.into_iter().map(Message::parse).collect()).ok_or_else(|| invalid("bad messages"))
    }
    /// Waits for the next notice after `ask(SUBSCRIBE)`.
    pub fn notice(&mut self) -> io::Result<Header> {
        let f = if self.waiting.is_empty() { Frame::read(&self.socket)? } else { self.waiting.remove(0) };
        read_header(&mut Fields(&f.body)).filter(|_| f.command == levin::NEW_HEADERS).ok_or_else(|| invalid("not a header"))
    }
}
fn read_header(f: &mut Fields) -> Option<Header> {
    Some(Header {
        seq: f.u64()?,
        id: f.take(32)?.try_into().ok()?,
        expires: f.u32()?,
        one_time: f.take(32)?.try_into().ok()?,
        tag: f.u8()?,
        size: f.u32()?,
    })
}
