//! LM-OTS (RFC 8554, LMOTS_SHA256_N32_W8): a hash-based one-time signature.
//!
//! Its security rests on SHA-256 alone, so no known quantum attack breaks it.
//! Signing two different messages with one key lets others forge, which is why
//! `Key::sign` consumes the key and the ledger retires a lock on first use.
use crate::{hash, random, Hash};
use borsh::{BorshDeserialize, BorshSerialize};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop};

const P: usize = 34;
const Q: [u8; 4] = [0; 4]; // each key is its own one-leaf tree
const TYPE: [u8; 4] = [0, 0, 0, 4];

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Signature {
    pub id: [u8; 16],
    pub c: [u8; 32],
    pub y: [[u8; 32]; P],
}

/// A one-time signing key. It cannot be cloned, and signing uses it up.
#[derive(Zeroize, ZeroizeOnDrop, BorshSerialize, BorshDeserialize)]
pub struct Key {
    seed: [u8; 32],
}

fn sha(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}
/// Walk one Winternitz chain from step `from` up to (not including) `to`.
fn walk(id: &[u8; 16], q: &[u8; 4], i: usize, mut v: [u8; 32], from: u8, to: u8) -> [u8; 32] {
    for j in from..to {
        v = sha(&[id, q, &(i as u16).to_be_bytes(), &[j], &v]);
    }
    v
}
/// The message digest followed by its checksum, one chain position per byte.
fn digits(id: &[u8; 16], q: &[u8; 4], c: &[u8; 32], msg: &[u8]) -> [u8; P] {
    let d = sha(&[id, q, &[0x81, 0x81], c, msg]);
    let sum: u16 = d.iter().map(|&b| 255 - u16::from(b)).sum();
    let mut out = [0; P];
    out[..32].copy_from_slice(&d);
    out[32..].copy_from_slice(&sum.to_be_bytes());
    out
}
/// RFC 8554 algorithm 4b: the public key K that this signature implies.
fn candidate(id: &[u8; 16], q: &[u8; 4], c: &[u8; 32], y: &[[u8; 32]; P], msg: &[u8]) -> [u8; 32] {
    let a = digits(id, q, c, msg);
    let mut h = Sha256::new();
    h.update(id);
    h.update(q);
    h.update([0x80, 0x80]);
    for i in 0..P {
        h.update(walk(id, q, i, y[i], a[i], 255));
    }
    h.finalize().into()
}
fn lock_of(id: &[u8; 16], k: &[u8; 32]) -> Hash {
    hash(&[b"FROZEN-OPUS/LOCK/1", &TYPE, id, k])
}

impl Key {
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self { seed }
    }
    fn id(&self) -> [u8; 16] {
        hash(&[b"FROZEN-OPUS/OTS-ID/1", &self.seed])[..16]
            .try_into()
            .unwrap()
    }
    fn start(&self, id: &[u8; 16], i: usize) -> [u8; 32] {
        sha(&[id, &Q, &(i as u16).to_be_bytes(), &[0xff], &self.seed])
    }
    /// The 32-byte lock that coins are paid to.
    pub fn lock(&self) -> Hash {
        let id = self.id();
        let mut h = Sha256::new();
        h.update(id);
        h.update(Q);
        h.update([0x80, 0x80]);
        for i in 0..P {
            h.update(walk(&id, &Q, i, self.start(&id, i), 0, 255));
        }
        lock_of(&id, &h.finalize().into())
    }
    /// Sign once. The key is wiped when this returns.
    pub fn sign(self, msg: &[u8]) -> Signature {
        let id = self.id();
        let c = random();
        let a = digits(&id, &Q, &c, msg);
        let y = std::array::from_fn(|i| walk(&id, &Q, i, self.start(&id, i), 0, a[i]));
        Signature { id, c, y }
    }
}
/// The lock this signature opens for this message. Compare it with the claimed lock.
pub fn recover(sig: &Signature, msg: &[u8]) -> Hash {
    lock_of(&sig.id, &candidate(&sig.id, &Q, &sig.c, &sig.y, msg))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signs_once_and_binds_message() {
        let key = Key::from_seed([7; 32]);
        let lock = key.lock();
        let sig = key.sign(b"pay");
        assert_eq!(recover(&sig, b"pay"), lock);
        assert_ne!(recover(&sig, b"pax"), lock);
        for i in [0, 17, 33] {
            let mut bad = sig.clone();
            bad.y[i][0] ^= 1;
            assert_ne!(recover(&bad, b"pay"), lock);
        }
        let mut bad = sig.clone();
        bad.id[0] ^= 1;
        assert_ne!(recover(&bad, b"pay"), lock);
    }
    /// RFC 8554 appendix F, test case 1, top level: the LM-OTS signature must
    /// lead to the published Merkle root through the published path.
    #[test]
    fn rfc8554_vector() {
        let raw = include_str!("../tests/rfc8554-tc1.hex");
        let mut lines = raw.lines().map(|l| hex::decode(l).unwrap());
        let (public, sig, msg) = (
            lines.next().unwrap(),
            lines.next().unwrap(),
            lines.next().unwrap(),
        );
        let id: [u8; 16] = public[12..28].try_into().unwrap();
        let q: [u8; 4] = sig[..4].try_into().unwrap();
        assert_eq!(sig[4..8], TYPE);
        let c = sig[8..40].try_into().unwrap();
        let y: [[u8; 32]; P] =
            std::array::from_fn(|i| sig[40 + 32 * i..72 + 32 * i].try_into().unwrap());
        let path = &sig[40 + 32 * P + 4..];
        assert_eq!(path.len(), 5 * 32);
        let mut n = 32 + u32::from_be_bytes(q);
        let mut v = sha(&[
            &id,
            &n.to_be_bytes(),
            &[0x82, 0x82],
            &candidate(&id, &q, &c, &y, &msg),
        ]);
        for p in path.chunks(32) {
            let (l, r) = if n & 1 == 1 { (p, &v[..]) } else { (&v[..], p) };
            v = sha(&[&id, &(n / 2).to_be_bytes(), &[0x83, 0x83], l, r]);
            n /= 2;
        }
        assert_eq!(v, public[28..60]);
    }
}
