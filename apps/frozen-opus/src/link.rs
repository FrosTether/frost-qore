//! Links between nodes: RTP packets with Opus audio, 50 a second in each
//! direction, whether or not there is anything to say. Every packet has the
//! same size, so a watcher sees that two nodes are connected but not when a
//! payment, block or prompt passes.
//!
//! The handshake is two FroZen pairings: one to the server's pinned key (proves
//! the server) and one to a fresh client key (forward secrecy). After that the
//! AES-256-GCM key rotates every 64 packets through a one-way chain, and links
//! are rebuilt with fresh keys every hour.
use crate::{
    hash,
    opus::{self, Hum, ROOM},
    random, same,
    seal::{self, Identity, Key},
    Hash, R,
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    net::{SocketAddr, ToSocketAddrs, UdpSocket},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub const MAX_MESSAGE: usize = 1 << 20;
const TICK: Duration = Duration::from_millis(20);
const RESEND: Duration = Duration::from_millis(250);
const IDLE: Duration = Duration::from_secs(12);
const MAX_AGE: Duration = Duration::from_secs(3600);
const MAX_LINKS: usize = 64;
const MAX_QUEUE: usize = 4 << 20;
const WINDOW: u32 = 64;
const EPOCH: u64 = 64; // packets per key
const MAX_SKIP: u64 = 512; // epochs a receiver will jump ahead
const RTP: usize = 12;
const HEAD: usize = 18; // seq, ack, ack bitmap, length
const SEGMENT: usize = ROOM - 1 - 16 - HEAD;
const HELLO: u8 = 0;
const COOKIE: u8 = 1;
const INIT: u8 = 2;
const REPLY: u8 = 3;
const DATA: u8 = 4;
const PART: usize = 1000;

pub type ConnId = u64;
#[derive(Debug)]
pub enum Event {
    /// A link is ready. Outbound links carry the server's pin; inbound callers are anonymous.
    Up(ConnId, Option<Hash>),
    Msg(ConnId, Vec<u8>),
    Down(ConnId),
}

/// The hash a node address pins: `HOST:PORT#PIN`.
pub fn pin(public: &[u8]) -> Hash {
    hash(&[b"FROZEN-OPUS/PIN/1", public])
}

/// One direction's rotating key. Old keys can't be recomputed from the current state.
struct Rotor {
    epoch: u64,
    chain: Key,
    key: Key,
    last: Option<(u64, Key)>,
}
impl Rotor {
    fn new(root: &Key, label: &[u8]) -> Self {
        let chain = seal::derive(&root[..], &[b"frozen-opus dir", label]);
        let key = seal::derive(&chain[..], &[b"frozen-opus key"]);
        Self {
            epoch: 0,
            chain,
            key,
            last: None,
        }
    }
    fn turn(&mut self) {
        self.chain = seal::derive(&self.chain[..], &[b"frozen-opus chain"]);
        let next = seal::derive(&self.chain[..], &[b"frozen-opus key"]);
        self.last = Some((self.epoch, std::mem::replace(&mut self.key, next)));
        self.epoch += 1;
    }
    fn seal(&mut self, n: u64, aad: &[u8], plain: &[u8]) -> Vec<u8> {
        while self.epoch < n / EPOCH {
            self.turn();
        }
        seal::encrypt(&self.key, &nonce(n), aad, plain)
    }
    /// Only moves forward after a packet has proved itself.
    fn open(&mut self, n: u64, aad: &[u8], body: &[u8]) -> R<Vec<u8>> {
        let e = n / EPOCH;
        if e == self.epoch {
            return seal::decrypt(&self.key, &nonce(n), aad, body);
        }
        if e < self.epoch {
            let k = self
                .last
                .as_ref()
                .filter(|l| l.0 == e)
                .ok_or("old key is gone")?;
            return seal::decrypt(&k.1, &nonce(n), aad, body);
        }
        if e - self.epoch > MAX_SKIP {
            return Err("too far ahead".into());
        }
        let mut ahead = Self {
            epoch: self.epoch,
            chain: self.chain.clone(),
            key: self.key.clone(),
            last: None,
        };
        while ahead.epoch < e {
            ahead.turn();
        }
        let plain = seal::decrypt(&ahead.key, &nonce(n), aad, body)?;
        *self = ahead;
        Ok(plain)
    }
}
fn nonce(n: u64) -> [u8; 12] {
    let mut b = [0; 12];
    b[4..].copy_from_slice(&n.to_be_bytes());
    b
}

/// An ordered, reliable message stream over packets that may be lost or reordered.
#[derive(Default)]
struct Stream {
    out: VecDeque<u8>,
    flying: BTreeMap<u32, (Vec<u8>, Instant)>,
    next: u32,
    want: u32,
    early: BTreeMap<u32, Vec<u8>>,
    inbox: Vec<u8>,
}
impl Stream {
    fn push(&mut self, m: &[u8]) -> bool {
        if m.len() > MAX_MESSAGE || self.out.len() + m.len() > MAX_QUEUE {
            return false;
        }
        self.out.extend((m.len() as u32).to_be_bytes());
        self.out.extend(m);
        true
    }
    /// Plaintext of the next packet. Always the same size.
    fn packet(&mut self, now: Instant) -> Vec<u8> {
        let mut pick = None;
        if let Some((s, f)) = self
            .flying
            .iter_mut()
            .find(|(_, f)| now.duration_since(f.1) >= RESEND)
        {
            f.1 = now;
            pick = Some((*s, f.0.clone()));
        } else if !self.out.is_empty()
            && self
                .flying
                .keys()
                .next()
                .is_none_or(|s| self.next - s < WINDOW)
        {
            let n = self.out.len().min(SEGMENT);
            let data: Vec<u8> = self.out.drain(..n).collect();
            self.flying.insert(self.next, (data.clone(), now));
            pick = Some((self.next, data));
            self.next += 1;
        }
        let bits = self
            .early
            .keys()
            .fold(0u64, |b, s| b | 1 << (s - self.want - 1));
        let (seq, data) = pick.unwrap_or_default();
        let mut p = Vec::with_capacity(HEAD + SEGMENT);
        p.extend(seq.to_be_bytes());
        p.extend(self.want.to_be_bytes());
        p.extend(bits.to_be_bytes());
        p.extend((data.len() as u16).to_be_bytes());
        p.extend(data);
        p.resize(HEAD + SEGMENT, 0);
        p
    }
    /// Take in one authentic packet and return the messages it completes.
    fn take(&mut self, p: &[u8]) -> R<Vec<Vec<u8>>> {
        let int = |a: usize| u32::from_be_bytes(p[a..a + 4].try_into().unwrap());
        let (seq, ack) = (int(0), int(4));
        let bits = u64::from_be_bytes(p[8..16].try_into().unwrap());
        let len = u16::from_be_bytes([p[16], p[17]]) as usize;
        if len > SEGMENT || ack > self.next {
            return Err("bad stream packet".into());
        }
        self.flying.retain(|s, _| {
            *s >= ack && (*s == ack || s - ack > 64 || bits >> (s - ack - 1) & 1 == 0)
        });
        if len > 0 && seq >= self.want && seq - self.want < WINDOW {
            self.early.insert(seq, p[HEAD..HEAD + len].to_vec());
            while let Some(d) = self.early.remove(&self.want) {
                self.inbox.extend(d);
                self.want += 1;
            }
        }
        let (mut done, mut at) = (vec![], 0);
        while let Some(h) = self.inbox.get(at..at + 4) {
            let n = u32::from_be_bytes(h.try_into().unwrap()) as usize;
            if n > MAX_MESSAGE {
                return Err("message too long".into());
            }
            let Some(m) = self.inbox.get(at + 4..at + 4 + n) else {
                break;
            };
            done.push(m.to_vec());
            at += 4 + n;
        }
        self.inbox.drain(..at);
        Ok(done)
    }
}

enum Phase {
    /// Client: collecting the server's public key, one cookie-sized answer at a time.
    Asking {
        pin: Hash,
        parts: [Option<Vec<u8>>; 2],
    },
    /// Client: handshake sent, waiting for the reply.
    Pairing {
        pin: Hash,
        first: Key,
        eph: Box<Identity>,
        server: Vec<u8>,
        init: Vec<u8>,
        cookie: [u8; 16],
        reply: [Option<Vec<u8>>; 2],
    },
    /// Server: collecting the client's handshake.
    Greeting { parts: [Option<Vec<u8>>; 3] },
    Open {
        tx: Rotor,
        rx: Rotor,
        seen: (u64, u64),
        answer: Option<Vec<u8>>,
    },
}
struct Conn {
    addr: SocketAddr,
    ssrc: u32,
    n: u64,
    phase: Phase,
    stream: Stream,
    born: Instant,
    heard: Instant,
    asked: Option<Instant>,
}
struct Inner {
    conns: HashMap<ConnId, Conn>,
    route: HashMap<(SocketAddr, u32), ConnId>,
    last: ConnId,
    hum: Hum,
    audio: Vec<u8>,
}
/// One UDP socket and all links on it.
pub struct Endpoint {
    socket: UdpSocket,
    me: Identity,
    secret: [u8; 32],
    serve: bool,
    inner: Mutex<Inner>,
    events: Mutex<Sender<Event>>,
    stop: AtomicBool,
}

fn split(b: &[u8], i: usize) -> Vec<u8> {
    b.chunks(PART).nth(i).unwrap_or_default().to_vec()
}
/// Handshake packets are padded with random bytes to the same size as all others.
fn control(kind: u8, index: u8, cookie: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut b = vec![kind, index];
    b.extend(cookie);
    b.extend((data.len() as u16).to_be_bytes());
    b.extend(data);
    let fill: [u8; ROOM] = random();
    b.extend(&fill[b.len()..]);
    b
}
fn rtp(n: u64, ssrc: u32) -> [u8; RTP] {
    let mut h = [0; RTP];
    h[0] = 0x80; // version 2
    h[1] = 111; // the usual dynamic payload type for Opus
    h[2..4].copy_from_slice(&(n as u16).to_be_bytes());
    h[4..8].copy_from_slice(&((n * opus::FRAME as u64) as u32).to_be_bytes());
    h[8..].copy_from_slice(&ssrc.to_be_bytes());
    h
}
fn packet(n: u64, ssrc: u32, audio: &[u8], body: &[u8]) -> R<Vec<u8>> {
    Ok([&rtp(n, ssrc)[..], &opus::embed(audio, body)?].concat())
}
fn keys(
    first: &Key,
    second: &Key,
    server: &[u8],
    init: &[u8],
    kx: &[u8],
    client: bool,
) -> (Rotor, Rotor, Key) {
    let ikm = zeroize::Zeroizing::new([&first[..], &second[..]].concat());
    let root = seal::derive(&ikm, &[b"frozen-opus link v1", &hash(&[server, init, kx])]);
    let (up, down) = (Rotor::new(&root, b"up"), Rotor::new(&root, b"down"));
    let confirm = seal::derive(&root[..], &[b"frozen-opus confirm"]);
    if client {
        (up, down, confirm)
    } else {
        (down, up, confirm)
    }
}

impl Endpoint {
    /// `serve` accepts callers. Without it only links we start exist.
    pub fn open(bind: &str, me: Identity, serve: bool) -> R<(Arc<Self>, Receiver<Event>)> {
        let socket = UdpSocket::bind(bind).map_err(|e| format!("could not open {bind}: {e}"))?;
        socket
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(|e| e.to_string())?;
        let mut hum = Hum::new()?;
        let audio = hum.frame()?;
        let (send, events) = std::sync::mpsc::channel();
        let ep = Arc::new(Self {
            socket,
            me,
            secret: random(),
            serve,
            inner: Mutex::new(Inner {
                conns: HashMap::new(),
                route: HashMap::new(),
                last: 0,
                hum,
                audio,
            }),
            events: Mutex::new(send),
            stop: AtomicBool::new(false),
        });
        let (a, b) = (ep.clone(), ep.clone());
        std::thread::spawn(move || a.receive());
        std::thread::spawn(move || b.beat());
        Ok((ep, events))
    }
    pub fn pin(&self) -> Hash {
        pin(self.me.public())
    }
    pub fn addr(&self) -> SocketAddr {
        self.socket.local_addr().expect("bound socket")
    }
    pub fn close(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn tune(&self, tip: &Hash) {
        self.inner.lock().unwrap().hum.tune(tip);
    }
    /// Start a link to `HOST:PORT#PIN`. `Event::Up` follows when it is ready.
    pub fn connect(&self, target: &str) -> R<ConnId> {
        let (host, p) = target
            .rsplit_once('#')
            .ok_or("a node address looks like HOST:PORT#PIN")?;
        let pin = crate::unhex32(p)?;
        let v4 = self.addr().is_ipv4();
        let addr = host
            .to_socket_addrs()
            .map_err(|e| format!("{host}: {e}"))?
            .find(|a| a.is_ipv4() == v4)
            .ok_or("no usable address")?;
        let ssrc = u32::from_be_bytes(random());
        let mut i = self.inner.lock().unwrap();
        Ok(i.add(
            addr,
            ssrc,
            Phase::Asking {
                pin,
                parts: [None, None],
            },
        ))
    }
    pub fn send(&self, id: ConnId, m: &[u8]) -> bool {
        let mut i = self.inner.lock().unwrap();
        i.conns
            .get_mut(&id)
            .is_some_and(|c| matches!(c.phase, Phase::Open { .. }) && c.stream.push(m))
    }
    pub fn drop_link(&self, id: ConnId) {
        let mut i = self.inner.lock().unwrap();
        self.remove(&mut i, id);
    }
    fn emit(&self, e: Event) {
        let _ = self.events.lock().unwrap().send(e);
    }
    fn remove(&self, i: &mut Inner, id: ConnId) {
        if let Some(c) = i.conns.remove(&id) {
            i.route.remove(&(c.addr, c.ssrc));
            self.emit(Event::Down(id));
        }
    }
    fn cookie(&self, from: &SocketAddr, ssrc: u32, slot: u64) -> [u8; 16] {
        let h = hash(&[
            b"cookie",
            &self.secret,
            from.to_string().as_bytes(),
            &ssrc.to_be_bytes(),
            &slot.to_be_bytes(),
        ]);
        h[..16].try_into().unwrap()
    }
    fn control(&self, to: SocketAddr, n: u64, ssrc: u32, audio: &[u8], body: &[u8]) {
        if let Ok(p) = packet(n, ssrc, audio, body) {
            let _ = self.socket.send_to(&p, to);
        }
    }

    /// 50 times a second: one packet on every link.
    fn beat(&self) {
        let mut next = Instant::now();
        while !self.stop.load(Ordering::Relaxed) {
            next += TICK;
            let now = Instant::now();
            if next > now {
                std::thread::sleep(next - now);
            } else if now - next > Duration::from_secs(1) {
                next = now; // the machine slept; don't burst
            }
            let now = Instant::now();
            let mut i = self.inner.lock().unwrap();
            if let Ok(a) = i.hum.frame() {
                i.audio = a;
            }
            let Inner { conns, audio, .. } = &mut *i;
            let mut dead = vec![];
            for (id, c) in conns.iter_mut() {
                if now - c.heard > IDLE || now - c.born > MAX_AGE {
                    dead.push(*id);
                    continue;
                }
                let due = c.asked.is_none_or(|t| now - t >= RESEND);
                match &mut c.phase {
                    Phase::Open { tx, .. } => {
                        let plain = c.stream.packet(now);
                        let n = c.n;
                        let head = rtp(n, c.ssrc);
                        // The RTP header is authenticated; the audio is public and derived from the chain.
                        let mut body = vec![DATA];
                        body.extend(tx.seal(n, &head, &plain));
                        self.control(c.addr, n, c.ssrc, audio, &body);
                        c.n += 1;
                    }
                    Phase::Asking { parts, .. } if due => {
                        c.asked = Some(now);
                        for (k, _) in parts.iter().enumerate().filter(|p| p.1.is_none()) {
                            self.control(
                                c.addr,
                                c.n,
                                c.ssrc,
                                audio,
                                &control(HELLO, k as u8, &[0; 16], &[]),
                            );
                            c.n += 1;
                        }
                    }
                    Phase::Pairing { init, cookie, .. } if due => {
                        c.asked = Some(now);
                        for k in 0..3 {
                            self.control(
                                c.addr,
                                c.n,
                                c.ssrc,
                                audio,
                                &control(INIT, k as u8, cookie, &split(init, k)),
                            );
                            c.n += 1;
                        }
                    }
                    _ => {}
                }
            }
            for id in dead {
                self.remove(&mut i, id);
            }
        }
    }

    fn receive(&self) {
        let mut buf = [0; 2048];
        while !self.stop.load(Ordering::Relaxed) {
            let Ok((n, from)) = self.socket.recv_from(&mut buf) else {
                continue;
            };
            let p = &buf[..n];
            if n != RTP + opus::PACKET || p[0] != 0x80 || p[1] != 111 {
                continue;
            }
            let Some(at) = opus::extract(&p[RTP..]) else {
                continue;
            };
            let body = &p[RTP + at..];
            if body.len() == ROOM {
                self.handle(from, p[..RTP].try_into().unwrap(), body);
            }
        }
    }
    fn handle(&self, from: SocketAddr, head: &[u8; RTP], body: &[u8]) {
        let ssrc = u32::from_be_bytes(head[8..].try_into().unwrap());
        let mut i = self.inner.lock().unwrap();
        let id = i.route.get(&(from, ssrc)).copied();
        if body[0] == DATA {
            if let Some(id) = id {
                self.data(&mut i, id, head, body);
            }
            return;
        }
        let k = body[1] as usize;
        let cookie: [u8; 16] = body[2..18].try_into().unwrap();
        let len = u16::from_be_bytes([body[18], body[19]]) as usize;
        if len > PART {
            return;
        }
        let data = &body[20..20 + len];
        let slot = crate::now() / 30;
        match body[0] {
            // One same-size answer per packet and no memory used, so a forged
            // sender address can't turn this node into an amplifier.
            HELLO if self.serve && k < 2 => {
                let c = self.cookie(&from, ssrc, slot);
                self.control(
                    from,
                    0,
                    ssrc,
                    &i.audio,
                    &control(COOKIE, k as u8, &c, &split(self.me.public(), k)),
                );
            }
            COOKIE if k < 2 => {
                if let Some(c) = id.and_then(|id| i.conns.get_mut(&id)) {
                    let Phase::Asking { pin: want, parts } = &mut c.phase else {
                        return;
                    };
                    parts[k] = Some(data.to_vec());
                    let [Some(a), Some(b)] = parts else { return };
                    let server = [&a[..], b].concat();
                    if !same(&pin(&server), want) {
                        *parts = [None, None]; // not the pinned node, or a forged part: ask again
                        return;
                    }
                    let Ok((first, kx)) = seal::join(&server) else {
                        return;
                    };
                    let eph = Box::new(Identity::generate());
                    let init = [&kx[..], eph.public()].concat();
                    c.phase = Phase::Pairing {
                        pin: *want,
                        first,
                        eph,
                        server,
                        init,
                        cookie,
                        reply: [None, None],
                    };
                    c.asked = None;
                }
            }
            INIT if self.serve && k < 3 => {
                if !(0..2).any(|b| same(&self.cookie(&from, ssrc, slot.saturating_sub(b)), &cookie))
                {
                    return;
                }
                let id = match id {
                    Some(id) => id,
                    None if i.conns.len() < MAX_LINKS => i.add(
                        from,
                        ssrc,
                        Phase::Greeting {
                            parts: [None, None, None],
                        },
                    ),
                    None => return,
                };
                let audio = i.audio.clone();
                let c = i.conns.get_mut(&id).unwrap();
                let mut up = false;
                if let Phase::Greeting { parts } = &mut c.phase {
                    parts[k] = Some(data.to_vec());
                    let [Some(x), Some(y), Some(z)] = parts else {
                        return;
                    };
                    let init = [&x[..], y, z].concat();
                    let paired = (|| {
                        if init.len() != seal::KX + seal::PUB {
                            return Err("handshake length".to_string());
                        }
                        let first = self.me.accept(&init[..seal::KX])?;
                        let (second, kx) = seal::join(&init[seal::KX..])?;
                        let (tx, rx, confirm) =
                            keys(&first, &second, self.me.public(), &init, &kx, false);
                        Ok((tx, rx, [&kx[..], &confirm[..]].concat()))
                    })();
                    let Ok((tx, rx, answer)) = paired else {
                        *parts = [None, None, None];
                        return;
                    };
                    c.phase = Phase::Open {
                        tx,
                        rx,
                        seen: (0, 0),
                        answer: Some(answer),
                    };
                    up = true;
                }
                // Repeat the stored answer while the client is still asking.
                if let Phase::Open {
                    answer: Some(a), ..
                } = &c.phase
                {
                    if up || k == 0 {
                        for part in 0..2 {
                            self.control(
                                from,
                                c.n,
                                ssrc,
                                &audio,
                                &control(REPLY, part as u8, &[0; 16], &split(a, part)),
                            );
                            c.n += 1;
                        }
                    }
                }
                if up {
                    self.emit(Event::Up(id, None));
                }
            }
            REPLY if k < 2 => {
                let Some(id) = id else { return };
                let c = i.conns.get_mut(&id).unwrap();
                let Phase::Pairing {
                    pin,
                    first,
                    eph,
                    server,
                    init,
                    reply,
                    ..
                } = &mut c.phase
                else {
                    return;
                };
                reply[k] = Some(data.to_vec());
                let [Some(a), Some(b)] = reply else { return };
                let all = [&a[..], b].concat();
                let ready = (|| {
                    let (kx, tag) = all.split_at_checked(seal::KX)?;
                    let second = eph.accept(kx).ok()?;
                    let (tx, rx, confirm) = keys(first, &second, server, init, kx, true);
                    same(tag, &confirm[..]).then_some((tx, rx))
                })();
                let Some((tx, rx)) = ready else {
                    *reply = [None, None]; // forged or damaged: the next resend brings a clean copy
                    return;
                };
                let pin = *pin;
                c.phase = Phase::Open {
                    tx,
                    rx,
                    seen: (0, 0),
                    answer: None,
                };
                c.heard = Instant::now();
                self.emit(Event::Up(id, Some(pin)));
            }
            _ => {}
        }
    }
    fn data(&self, i: &mut Inner, id: ConnId, head: &[u8; RTP], body: &[u8]) {
        let c = i.conns.get_mut(&id).unwrap();
        let Phase::Open {
            rx, seen, answer, ..
        } = &mut c.phase
        else {
            return;
        };
        let n = u64::from(u32::from_be_bytes(head[4..8].try_into().unwrap())) / opus::FRAME as u64;
        // Replay window: the highest packet number plus one, and the 64 before it.
        let old = seen.0.checked_sub(n + 1);
        if old.is_some_and(|d| d >= 64 || seen.1 >> d & 1 == 1) {
            return;
        }
        let Ok(plain) = rx.open(n, head, &body[1..]) else {
            return;
        };
        match old {
            Some(d) => seen.1 |= 1 << d,
            None => {
                let ahead = n + 1 - seen.0;
                *seen = (n + 1, if ahead < 64 { seen.1 << ahead | 1 } else { 1 });
            }
        }
        *answer = None;
        c.heard = Instant::now();
        match c.stream.take(&plain) {
            Ok(ms) => ms.into_iter().for_each(|m| self.emit(Event::Msg(id, m))),
            Err(_) => self.remove(i, id),
        }
    }
}
impl Inner {
    fn add(&mut self, addr: SocketAddr, ssrc: u32, phase: Phase) -> ConnId {
        self.last += 1;
        let now = Instant::now();
        let c = Conn {
            addr,
            ssrc,
            n: 0,
            phase,
            stream: Stream::default(),
            born: now,
            heard: now,
            asked: None,
        };
        self.conns.insert(self.last, c);
        self.route.insert((addr, ssrc), self.last);
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    /// A UDP relay that loses, repeats and reorders packets, and keeps a copy of them.
    fn bad_road(server: SocketAddr, lose: u8, log: Arc<Mutex<Vec<Vec<u8>>>>) -> SocketAddr {
        let front = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = front.local_addr().unwrap();
        let back = UdpSocket::bind("127.0.0.1:0").unwrap();
        let client = Arc::new(Mutex::new(None));
        let carry = move |from: UdpSocket,
                          to: UdpSocket,
                          up: bool,
                          client: Arc<Mutex<Option<SocketAddr>>>,
                          log: Arc<Mutex<Vec<Vec<u8>>>>| {
            std::thread::spawn(move || {
                let mut held: Option<Vec<u8>> = None;
                let mut buf = [0; 2048];
                while let Ok((n, a)) = from.recv_from(&mut buf) {
                    if up {
                        *client.lock().unwrap() = Some(a);
                    }
                    let dest = if up {
                        Some(server)
                    } else {
                        *client.lock().unwrap()
                    };
                    let Some(dest) = dest else { continue };
                    log.lock().unwrap().push(buf[..n].to_vec());
                    let dice: [u8; 2] = random();
                    if dice[0] % 100 < lose {
                        continue;
                    }
                    if dice[1] < 25 {
                        held = Some(buf[..n].to_vec());
                        continue;
                    }
                    let _ = to.send_to(&buf[..n], dest);
                    if let Some(h) = held.take() {
                        let _ = to.send_to(&h, dest);
                        let _ = to.send_to(&h, dest);
                    }
                }
            });
        };
        carry(
            front.try_clone().unwrap(),
            back.try_clone().unwrap(),
            true,
            client.clone(),
            log.clone(),
        );
        carry(back, front, false, client, log);
        addr
    }
    fn wait(r: &Receiver<Event>) -> Event {
        r.recv_timeout(Duration::from_secs(20)).expect("event")
    }
    #[test]
    fn survives_loss_and_hides_activity() {
        let (server, se) = Endpoint::open("127.0.0.1:0", Identity::generate(), true).unwrap();
        let log = Arc::new(Mutex::new(vec![]));
        let road = bad_road(server.addr(), 15, log.clone());
        let (client, ce) = Endpoint::open("127.0.0.1:0", Identity::generate(), false).unwrap();
        let id = client
            .connect(&format!("{road}#{}", hex::encode(server.pin())))
            .unwrap();
        assert!(matches!(wait(&ce), Event::Up(i, Some(p)) if i == id && p == server.pin()));
        let Event::Up(sid, None) = wait(&se) else {
            panic!()
        };
        let secret = b"a very recognisable sentence ".repeat(3000);
        assert!(client.send(id, &secret));
        assert!(client.send(id, b"second"));
        assert!(matches!(wait(&se), Event::Msg(_, m) if m == secret));
        assert!(matches!(wait(&se), Event::Msg(_, m) if m == b"second"));
        assert!(server.send(sid, b"back"));
        assert!(matches!(wait(&ce), Event::Msg(_, m) if m == b"back"));
        let log = log.lock().unwrap();
        assert!(log.iter().all(|p| p.len() == RTP + opus::PACKET));
        assert!(!log
            .iter()
            .any(|p| p.windows(16).any(|w| w == b"very recognisabl")));
        client.close();
        server.close();
    }
    #[test]
    fn wrong_pin_never_connects() {
        let (server, _se) = Endpoint::open("127.0.0.1:0", Identity::generate(), true).unwrap();
        let (client, ce) = Endpoint::open("127.0.0.1:0", Identity::generate(), false).unwrap();
        client
            .connect(&format!("{}#{}", server.addr(), hex::encode([1; 32])))
            .unwrap();
        assert!(ce.recv_timeout(Duration::from_secs(2)).is_err());
        client.close();
        server.close();
    }
    #[test]
    fn keys_rotate_and_forget() {
        let root = zeroize::Zeroizing::new([3; 32]);
        let (mut a, mut b) = (Rotor::new(&root, b"up"), Rotor::new(&root, b"up"));
        let first = a.seal(0, b"", b"x");
        let later = a.seal(EPOCH * 5, b"", b"y");
        assert_ne!(a.key, Rotor::new(&root, b"up").key);
        let far = nonce(0);
        assert!(b.open(EPOCH * 600, b"", &[0; 17]).is_err());
        assert!(b.open(EPOCH * 5, b"", &first).is_err());
        assert_eq!(b.epoch, 0, "a forged packet must not move the key");
        assert_eq!(b.open(EPOCH * 5, b"", &later).unwrap(), b"y");
        assert!(b.open(0, b"", &first).is_err(), "the first key is gone");
        assert!(seal::decrypt(&b.key, &far, b"", &first).is_err());
    }
}
