//! fOTR v2: an off-the-record channel for FrostQore that is post-quantum,
//! forward-secret and deniable.
//!
//! * Handshake: hybrid ML-KEM-1024 + X25519. The server is authenticated by
//!   decapsulating to its long-term key; a client may stay anonymous or prove
//!   its own long-term key the same way. No signatures anywhere, so a
//!   transcript proves nothing to a third party (deniable, as in OTR).
//! * Every message has its own key from a one-way hash chain, deleted after use
//!   (forward secrecy per message).
//! * Each time a side speaks after hearing from the other, it runs a fresh
//!   ML-KEM-1024 + X25519 ratchet step, so a stolen session heals
//!   (post-compromise security), and it publishes the MAC keys of messages it
//!   already checked, so old messages become forgeable by anyone (OTR's
//!   revealed MAC keys).
//! * Plaintext is padded to 256-byte buckets to hide its length.
//!
//! The design follows OTRv4 (DAKE, double ratchet, revealed MAC keys) and
//! Signal's PQXDH / ML-KEM ratchet work, with ML-KEM-1024 in the place of
//! OTRv4's classical DH. It has not had an outside review.
use chacha20::{
    cipher::{KeyIvInit, StreamCipher},
    XChaCha20,
};
use fips203::{ml_kem_1024 as kem, traits::*};
use rand_core::{OsRng, RngCore};
use sha3::{Digest, Sha3_256};
use std::io::{Read, Write};
use x25519_dalek::{PublicKey as XPub, StaticSecret};
use zeroize::{Zeroize, Zeroizing};

pub const EK: usize = 1568;
pub const CT: usize = 1568;
const DK: usize = 3168;
const PUB: usize = EK + 32;
const MAGIC: &[u8; 4] = b"FOT2";
const MAX_FRAME: usize = 1 << 20;
const PAD: usize = 256;

/// Candidate format discriminator only. A prefix does not authenticate a peer,
/// authorize a downgrade, or turn one codec into another. In particular,
/// RIFF/WAVE and Ogg/FLAC carriers require their own explicit decoders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireProfile {
    Fotr2Session,
    FrozenLsg1,
    FrozenIce1,
    Fotr1KeyContainer,
    Unknown,
}

impl WireProfile {
    /// Stable cross-stack label; not an authenticated negotiation value.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Fotr2Session => "fotr2-session",
            Self::FrozenLsg1 => "frozen-lsg1",
            Self::FrozenIce1 => "frozen-ice1",
            Self::Fotr1KeyContainer => "fotr1-key-container",
            Self::Unknown => "unknown",
        }
    }
}

pub fn identify_wire_profile(bytes: &[u8]) -> WireProfile {
    if bytes.starts_with(b"FOT2") {
        WireProfile::Fotr2Session
    } else if bytes.starts_with(b"LSG1") {
        WireProfile::FrozenLsg1
    } else if bytes.starts_with(b"ICE\x01\x01") {
        WireProfile::FrozenIce1
    } else if bytes.starts_with(b"FOTR\x01\x01\x01") {
        WireProfile::Fotr1KeyContainer
    } else {
        WireProfile::Unknown
    }
}

// The existing seal() limit did not account for maximum ratchet/reveal
// overhead plus padding. Preflight a conservative payload bound BEFORE
// changing any ratchet state, so the framed packet fits the receiver cap.
const MAX_RATCHET_HEADER: usize = 4 + EK + 32 + CT;
const MAX_REVEAL_HEADER: usize = 255 * 32;
const FRAME_OVERHEAD: usize = 4 + 4 + 1 + 1 + 32;
const MAX_PLAIN: usize =
    ((MAX_FRAME - FRAME_OVERHEAD - MAX_RATCHET_HEADER - MAX_REVEAL_HEADER) / PAD) * PAD - 4;

type R<T> = Result<T, &'static str>;
type Key = Zeroizing<[u8; 32]>;

fn kdf(label: &str, parts: &[&[u8]]) -> Key {
    let mut h = Sha3_256::new();
    h.update(b"FOTR2/");
    h.update(label.as_bytes());
    for p in parts {
        h.update((p.len() as u32).to_be_bytes());
        h.update(p);
    }
    Zeroizing::new(h.finalize().into())
}
fn random<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    OsRng.fill_bytes(&mut b);
    b
}
fn eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// A long-term fOTR identity: an ML-KEM-1024 key pair and an X25519 key.
pub struct Identity {
    dk: kem::DecapsKey,
    ek: [u8; EK],
    x: StaticSecret,
}
/// The public half of an identity, sent in the clear and pinned by fingerprint.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicId {
    pub ek: [u8; EK],
    pub x: [u8; 32],
}
impl PublicId {
    pub fn bytes(&self) -> Vec<u8> {
        [&self.ek[..], &self.x].concat()
    }
    pub fn parse(b: &[u8]) -> R<Self> {
        if b.len() != PUB {
            return Err("public identity length");
        }
        let ek: [u8; EK] = b[..EK].try_into().unwrap();
        kem::EncapsKey::try_from_bytes(ek)?;
        Ok(Self { ek, x: b[EK..].try_into().unwrap() })
    }
    /// 32 hex characters to compare out of band or pin in a node address.
    pub fn fingerprint(&self) -> String {
        hex::encode(&kdf("fingerprint", &[&self.ek, &self.x])[..16])
    }
}
impl Identity {
    pub fn generate() -> R<Self> {
        let (ek, dk) = kem::KG::try_keygen()?;
        Ok(Self { dk, ek: ek.into_bytes(), x: StaticSecret::random_from_rng(OsRng) })
    }
    pub fn public(&self) -> PublicId {
        PublicId { ek: self.ek, x: XPub::from(&self.x).to_bytes() }
    }
    /// Secret bytes (DK || X25519): keep them in a 0600 file.
    pub fn to_bytes(&self) -> Zeroizing<Vec<u8>> {
        let dk = Zeroizing::new(self.dk.clone().into_bytes());
        Zeroizing::new([&dk[..], &self.x.to_bytes()].concat())
    }
    pub fn from_bytes(b: &[u8]) -> R<Self> {
        if b.len() != DK + 32 {
            return Err("identity length");
        }
        let raw: Zeroizing<[u8; DK]> = Zeroizing::new(b[..DK].try_into().unwrap());
        let dk = kem::DecapsKey::try_from_bytes(*raw)?;
        // FIPS 203 decapsulation key = dk_pke || ek || H(ek) || z
        let ek: [u8; EK] = raw[1536..1536 + EK].try_into().unwrap();
        let x: [u8; 32] = b[DK..].try_into().unwrap();
        Ok(Self { dk, ek, x: StaticSecret::from(x) })
    }
}

fn encaps(ek: &[u8; EK]) -> R<(Key, [u8; CT])> {
    let (ss, ct) = kem::EncapsKey::try_from_bytes(*ek)?.try_encaps()?;
    Ok((Zeroizing::new(ss.into_bytes()), ct.into_bytes()))
}
fn decaps(dk: &kem::DecapsKey, ct: &[u8]) -> R<Key> {
    let ct = kem::CipherText::try_from_bytes(ct.try_into().map_err(|_| "ciphertext length")?)?;
    Ok(Zeroizing::new(dk.try_decaps(&ct)?.into_bytes()))
}
fn dh(secret: &StaticSecret, public: &[u8]) -> R<Key> {
    let p: [u8; 32] = public.try_into().map_err(|_| "x25519 length")?;
    let s = secret.diffie_hellman(&XPub::from(p));
    if !s.was_contributory() {
        return Err("weak x25519 key");
    }
    Ok(Zeroizing::new(s.to_bytes()))
}
fn xor(key: &[u8; 32], data: &mut [u8]) {
    XChaCha20::new(key.into(), &[0u8; 24].into()).apply_keystream(data);
}

/// One side's ratchet keys: current and previous, so a crossed message still opens.
struct Ratchet {
    dk: kem::DecapsKey,
    ek: [u8; EK],
    x: StaticSecret,
    prev: Option<(kem::DecapsKey, [u8; EK], StaticSecret)>,
}
impl Ratchet {
    fn fresh() -> R<Self> {
        let (ek, dk) = kem::KG::try_keygen()?;
        Ok(Self { dk, ek: ek.into_bytes(), x: StaticSecret::random_from_rng(OsRng), prev: None })
    }
    fn xpub(&self) -> [u8; 32] {
        XPub::from(&self.x).to_bytes()
    }
}

/// An established fOTR session over any byte stream.
pub struct Session {
    send_root: Key,
    recv_root: Key,
    send_chain: Key,
    recv_chain: Key,
    sent: u32,
    received: u32,
    heard: bool,
    mine: Ratchet,
    peer_ek: [u8; EK],
    peer_x: [u8; 32],
    reveal: Vec<Key>,
    /// The peer's long-term identity, when it proved one.
    pub peer: Option<PublicId>,
    label: (&'static str, &'static str),
}

fn frame_write(mut w: impl Write, b: &[u8]) -> std::io::Result<()> {
    if b.is_empty() || b.len() > MAX_FRAME {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    w.write_all(MAGIC)?;
    w.write_all(&(b.len() as u32).to_be_bytes())?;
    w.write_all(b)?;
    w.flush()
}
fn frame_read(mut r: impl Read) -> std::io::Result<Vec<u8>> {
    let mut head = [0; 8];
    r.read_exact(&mut head)?;
    let n = u32::from_be_bytes(head[4..].try_into().unwrap()) as usize;
    if identify_wire_profile(&head) != WireProfile::Fotr2Session || n == 0 || n > MAX_FRAME {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let mut b = vec![0; n];
    r.read_exact(&mut b)?;
    Ok(b)
}
fn io<T>(r: std::io::Result<T>) -> R<T> {
    r.map_err(|_| "connection")
}

impl Session {
    fn new(root: &Key, client: bool, mine: Ratchet, peer_ek: [u8; EK], peer_x: [u8; 32], peer: Option<PublicId>) -> Self {
        let (out, inn) = if client { ("c2s", "s2c") } else { ("s2c", "c2s") };
        let (send_root, recv_root) = (kdf(out, &[&root[..]]), kdf(inn, &[&root[..]]));
        Self {
            send_chain: kdf("chain", &[&send_root[..]]),
            recv_chain: kdf("chain", &[&recv_root[..]]),
            send_root,
            recv_root,
            sent: 0,
            received: 0,
            heard: false,
            mine,
            peer_ek,
            peer_x,
            reveal: vec![],
            peer,
            label: (out, inn),
        }
    }

    /// Seal one message. Ratchets first if the peer spoke since our last message.
    pub fn seal(&mut self, plain: &[u8]) -> R<Vec<u8>> {
        if plain.len() > MAX_PLAIN {
            return Err("message too long");
        }
        let mut head = self.sent.to_be_bytes().to_vec();
        let ratchet = self.heard && self.sent > 0;
        head.push(ratchet as u8);
        if ratchet {
            let (ss, ct) = encaps(&self.peer_ek)?;
            let next = Ratchet::fresh()?;
            let xs = dh(&next.x, &self.peer_x)?;
            head.extend_from_slice(&kdf("ek-id", &[&self.peer_ek])[..4]);
            head.extend_from_slice(&next.ek);
            head.extend_from_slice(&next.xpub());
            head.extend_from_slice(&ct);
            self.send_root = kdf("ratchet", &[&self.send_root[..], &ss[..], &xs[..]]);
            self.send_chain = kdf("chain", &[&self.send_root[..]]);
            let old = std::mem::replace(&mut self.mine, next);
            self.mine.prev = Some((old.dk, old.ek, old.x));
        }
        self.heard = false;
        let reveal: Vec<Key> = std::mem::take(&mut self.reveal);
        head.push(reveal.len().min(255) as u8);
        for k in reveal.iter().take(255) {
            head.extend_from_slice(&k[..]);
        }
        let mk = kdf("message", &[&self.send_chain[..]]);
        self.send_chain = kdf("chain", &[&self.send_chain[..]]);
        self.sent = self.sent.checked_add(1).ok_or("rekey: too many messages")?;
        let (ek, mac) = (kdf("enc", &[&mk[..]]), kdf("mac", &[&mk[..]]));
        let mut body = (plain.len() as u32).to_be_bytes().to_vec();
        body.extend_from_slice(plain);
        body.resize(body.len().div_ceil(PAD) * PAD, 0);
        xor(&ek, &mut body);
        let tag = kdf("tag", &[&mac[..], &head, &body]);
        Ok([&(head.len() as u32).to_be_bytes()[..], &head, &body, &tag[..]].concat())
    }

    /// Open the next message in order. Returns the plaintext.
    pub fn open(&mut self, frame: &[u8]) -> R<Vec<u8>> {
        let bad = "bad fOTR message";
        if !(4 + 6 + 32..=MAX_FRAME).contains(&frame.len()) {
            return Err(bad);
        }
        let hl = u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize;
        if hl > frame.len() - 4 - 32 || hl < 6 {
            return Err(bad);
        }
        let (head, rest) = frame[4..].split_at(hl);
        let (body, tag) = rest.split_at(rest.len() - 32);
        if u32::from_be_bytes(head[..4].try_into().unwrap()) != self.received || body.len() % PAD != 0 || body.is_empty() {
            return Err("message out of order or replayed");
        }
        // Work on copies, so a forged message leaves the session untouched.
        let (mut root, mut chain) = (self.recv_root.clone(), self.recv_chain.clone());
        let mut at = 5;
        let mut swap = None;
        if head[4] == 1 {
            let need = 4 + EK + 32 + CT;
            let r = head.get(at..at + need).ok_or(bad)?;
            let id = &r[..4];
            let (dk, x) = if eq(id, &kdf("ek-id", &[&self.mine.ek])[..4]) {
                (&self.mine.dk, &self.mine.x)
            } else if let Some((dk, _, x)) = self.mine.prev.as_ref().filter(|p| eq(id, &kdf("ek-id", &[&p.1])[..4])) {
                (dk, x)
            } else {
                return Err(bad);
            };
            let (new_ek, new_x, ct) = (&r[4..4 + EK], &r[4 + EK..4 + EK + 32], &r[4 + EK + 32..]);
            let ss = decaps(dk, ct)?;
            let xs = dh(x, new_x)?;
            root = kdf("ratchet", &[&root[..], &ss[..], &xs[..]]);
            chain = kdf("chain", &[&root[..]]);
            let ek: [u8; EK] = new_ek.try_into().unwrap();
            kem::EncapsKey::try_from_bytes(ek)?;
            swap = Some((ek, <[u8; 32]>::try_from(new_x).unwrap()));
            at += need;
        } else if head[4] != 0 {
            return Err(bad);
        }
        let count = usize::from(*head.get(at).ok_or(bad)?);
        if head.len() != at + 1 + 32 * count {
            return Err(bad);
        }
        let mk = kdf("message", &[&chain[..]]);
        let (ek, mac) = (kdf("enc", &[&mk[..]]), kdf("mac", &[&mk[..]]));
        if !eq(&kdf("tag", &[&mac[..], head, body])[..], tag) {
            return Err(bad);
        }
        let mut plain = body.to_vec();
        xor(&ek, &mut plain);
        let n = u32::from_be_bytes(plain[..4].try_into().unwrap()) as usize;
        if n > plain.len() - 4 || plain[4 + n..].iter().any(|&b| b != 0) {
            plain.zeroize();
            return Err(bad);
        }
        // Commit: advance the chain, adopt the peer's new ratchet keys, queue the MAC key to reveal.
        self.recv_root = root;
        self.recv_chain = kdf("chain", &[&chain[..]]);
        if let Some((ek, x)) = swap {
            self.peer_ek = ek;
            self.peer_x = x;
        }
        self.received += 1;
        self.heard = true;
        self.reveal.push(mac);
        let out = plain[4..4 + n].to_vec();
        plain.zeroize();
        Ok(out)
    }

    pub fn send(&mut self, w: impl Write, plain: &[u8]) -> R<()> {
        let f = self.seal(plain)?;
        io(frame_write(w, &f))
    }
    pub fn recv(&mut self, r: impl Read) -> R<Vec<u8>> {
        let f = io(frame_read(r))?;
        self.open(&f)
    }
    /// Directions, for tests and diagnostics.
    pub fn labels(&self) -> (&'static str, &'static str) {
        self.label
    }
}

/// Client handshake. `pin` is the server's fingerprint; `me` proves our own
/// identity (mutual mode, for chat) or stays anonymous (node RPC).
pub fn connect<S: Read + Write>(mut s: S, pin: &str, me: Option<&Identity>) -> R<(S, Session)> {
    let hello = io(frame_read(&mut s))?;
    let server = PublicId::parse(&hello)?;
    if !eq(server.fingerprint().as_bytes(), pin.to_ascii_lowercase().as_bytes()) {
        return Err("server fingerprint does not match the pinned one");
    }
    let eph = Ratchet::fresh()?;
    let (ss_s, ct_s) = encaps(&server.ek)?;
    let x1 = dh(&eph.x, &server.x)?;
    let mut m1 = vec![me.is_some() as u8];
    m1.extend_from_slice(&eph.ek);
    m1.extend_from_slice(&eph.xpub());
    m1.extend_from_slice(&ct_s);
    let hide = kdf("hide-id", &[&hello, &ss_s[..], &x1[..], &m1]);
    if let Some(id) = me {
        let mut pid = id.public().bytes();
        xor(&hide, &mut pid);
        let t = kdf("hide-tag", &[&hide[..], &pid]);
        m1.extend_from_slice(&pid);
        m1.extend_from_slice(&t[..]);
    }
    io(frame_write(&mut s, &m1))?;
    let m2 = io(frame_read(&mut s))?;
    let want = EK + 32 + CT + if me.is_some() { CT } else { 0 } + 32;
    if m2.len() != want {
        return Err("bad handshake reply");
    }
    let (sek, rest) = m2.split_at(EK);
    let (sx, rest) = rest.split_at(32);
    let (ct_e, rest) = rest.split_at(CT);
    let ss_e = decaps(&eph.dk, ct_e)?;
    let x2 = dh(&eph.x, sx)?;
    let (ss_c, x3, rest) = match me {
        Some(id) => {
            let (ct_c, rest) = rest.split_at(CT);
            (decaps(&id.dk, ct_c)?, dh(&id.x, sx)?, rest)
        }
        None => (Zeroizing::new([0; 32]), Zeroizing::new([0; 32]), rest),
    };
    let th = kdf("transcript", &[&hello, &m1, &m2[..m2.len() - 32]]);
    let root = kdf("root", &[&th[..], &ss_s[..], &ss_e[..], &ss_c[..], &x1[..], &x2[..], &x3[..]]);
    if !eq(&kdf("confirm", &[&root[..]])[..], rest) {
        return Err("server failed to prove its key");
    }
    let peer_ek: [u8; EK] = sek.try_into().unwrap();
    kem::EncapsKey::try_from_bytes(peer_ek)?;
    let sess = Session::new(&root, true, eph, peer_ek, sx.try_into().unwrap(), Some(server));
    Ok((s, sess))
}

/// Server handshake with our long-term identity. The session's `peer` is the
/// client's identity when it proved one, None for an anonymous client.
pub fn accept<S: Read + Write>(mut s: S, me: &Identity) -> R<(S, Session)> {
    let hello = me.public().bytes();
    io(frame_write(&mut s, &hello))?;
    let m1 = io(frame_read(&mut s))?;
    let base = 1 + EK + 32 + CT;
    if !(m1.len() == base && m1[0] == 0 || m1.len() == base + PUB + 32 && m1[0] == 1) {
        return Err("bad handshake");
    }
    let (cek, cx, ct_s) = (&m1[1..1 + EK], &m1[1 + EK..1 + EK + 32], &m1[1 + EK + 32..base]);
    let ss_s = decaps(&me.dk, ct_s)?;
    let x1 = dh(&me.x, cx)?;
    let hide = kdf("hide-id", &[&hello, &ss_s[..], &x1[..], &m1[..base]]);
    let client = if m1[0] == 1 {
        let (pid, t) = m1[base..].split_at(PUB);
        if !eq(&kdf("hide-tag", &[&hide[..], pid])[..], t) {
            return Err("bad handshake");
        }
        let mut pid = pid.to_vec();
        xor(&hide, &mut pid);
        Some(PublicId::parse(&pid)?)
    } else {
        None
    };
    let cek: [u8; EK] = cek.try_into().unwrap();
    let eph = Ratchet::fresh()?;
    let (ss_e, ct_e) = encaps(&cek)?;
    let x2 = dh(&eph.x, cx)?;
    let mut m2 = eph.ek.to_vec();
    m2.extend_from_slice(&eph.xpub());
    m2.extend_from_slice(&ct_e);
    let (ss_c, x3) = match &client {
        Some(c) => {
            let (ss, ct) = encaps(&c.ek)?;
            m2.extend_from_slice(&ct);
            (ss, dh(&eph.x, &c.x)?)
        }
        None => (Zeroizing::new([0; 32]), Zeroizing::new([0; 32])),
    };
    let th = kdf("transcript", &[&hello, &m1, &m2]);
    let root = kdf("root", &[&th[..], &ss_s[..], &ss_e[..], &ss_c[..], &x1[..], &x2[..], &x3[..]]);
    m2.extend_from_slice(&kdf("confirm", &[&root[..]])[..]);
    io(frame_write(&mut s, &m2))?;
    let sess = Session::new(&root, false, eph, cek, cx.try_into().unwrap(), client);
    Ok((s, sess))
}

#[cfg(test)]
mod tests;
