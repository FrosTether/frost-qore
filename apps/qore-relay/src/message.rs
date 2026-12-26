//! One sealed message as nodes see it: when it dies, a one-time public key, a
//! one-byte view tag, proof of a little work, and bytes only the receiver opens.
use crate::levin::Fields;
use sha3::{Digest, Sha3_256};

pub type Hash = [u8; 32];

pub const MAX_PAYLOAD: usize = 256 * 1024;
pub const MAX_LIFE: u64 = 14 * DAY;
const DAY: u64 = 86_400;
/// How far apart clocks may be.
const SLACK: u64 = 600;
const VERSION: u8 = 1;
const FIXED: usize = 1 + 4 + 32 + 1 + 8 + 4;
/// Hashes a small message that lives under a day costs, on average.
const BASE_WORK: u64 = 1 << 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// Unix seconds.
    pub expires: u32,
    /// R = rG: a fresh key for every message, as in a CryptoNote transaction.
    pub one_time: [u8; 32],
    /// First byte of a hash of the shared secret. Lets a phone skip 255 of 256
    /// messages that aren't its own.
    pub tag: u8,
    pub nonce: u64,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Bad,
    Expired,
    TooLong,
    LittleWork,
}

impl Message {
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(FIXED + self.payload.len());
        b.push(VERSION);
        b.extend(self.expires.to_le_bytes());
        b.extend(self.one_time);
        b.push(self.tag);
        b.extend(self.nonce.to_le_bytes());
        b.extend((self.payload.len() as u32).to_le_bytes());
        b.extend(&self.payload);
        b
    }

    pub fn parse(b: &[u8]) -> Option<Self> {
        let mut f = Fields(b);
        if f.u8()? != VERSION {
            return None;
        }
        let m = Self {
            expires: f.u32()?,
            one_time: f.take(32)?.try_into().ok()?,
            tag: f.u8()?,
            nonce: f.u64()?,
            payload: {
                let n = f.u32()? as usize;
                f.take(n)?.to_vec()
            },
        };
        (f.0.is_empty() && !m.payload.is_empty() && m.payload.len() <= MAX_PAYLOAD).then_some(m)
    }

    pub fn id(&self) -> Hash {
        Sha3_256::digest(self.bytes()).into()
    }

    fn work_start(&self) -> Sha3_256 {
        let mut h = Sha3_256::new();
        h.update(b"QORE-RELAY-WORK-V1");
        h.update([VERSION]);
        h.update(self.expires.to_le_bytes());
        h.update(self.one_time);
        h.update([self.tag]);
        h.update(Sha3_256::digest(&self.payload));
        h
    }
    fn worked(start: &Sha3_256, nonce: u64, work: u64) -> bool {
        let mut h = start.clone();
        h.update(nonce.to_le_bytes());
        u64::from_be_bytes(h.finalize()[..8].try_into().unwrap()) <= u64::MAX / work
    }

    /// Finds a nonce, so filling every node's pool costs real time.
    pub fn mine(&mut self, now: u64) {
        let work = work(self.payload.len(), (self.expires as u64).saturating_sub(now));
        let start = self.work_start();
        self.nonce = (0..).find(|&n| Self::worked(&start, n, work)).unwrap();
    }

    pub fn check(&self, now: u64) -> Result<(), Refusal> {
        let expires = self.expires as u64;
        if self.payload.is_empty() || self.payload.len() > MAX_PAYLOAD {
            return Err(Refusal::Bad);
        }
        if expires <= now {
            return Err(Refusal::Expired);
        }
        if expires > now + MAX_LIFE + SLACK {
            return Err(Refusal::TooLong);
        }
        let work = work(self.payload.len(), (expires - now).saturating_sub(SLACK));
        if !Self::worked(&self.work_start(), self.nonce, work) {
            return Err(Refusal::LittleWork);
        }
        Ok(())
    }
}

/// Bigger and longer-lived messages take more. It only falls as a message
/// ages, so one that was good enough stays good enough at the next node.
pub fn work(size: usize, life: u64) -> u64 {
    BASE_WORK * (1 + size as u64 / 4096) * (1 + life / DAY)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(now: u64, life: u64, size: usize) -> Message {
        let mut m = Message { expires: (now + life) as u32, one_time: [9; 32], tag: 3, nonce: 0, payload: vec![1; size] };
        m.mine(now);
        m
    }

    #[test]
    fn round_trip_and_limits() {
        let now = 1_800_000_000;
        let m = sample(now, 3600, 50);
        assert_eq!(Message::parse(&m.bytes()).unwrap(), m);
        let b = m.bytes();
        for n in 0..b.len() {
            assert!(Message::parse(&b[..n]).is_none());
        }
        assert!(Message::parse(&[&b[..], &[0]].concat()).is_none());
        assert_eq!(m.check(now), Ok(()));
        assert_eq!(m.check(now + 3600), Err(Refusal::Expired));
        let far = Message { expires: (now + MAX_LIFE + SLACK + 1) as u32, ..m.clone() };
        assert_eq!(far.check(now), Err(Refusal::TooLong));
        for changed in [
            Message { expires: m.expires + 1, ..m.clone() },
            Message { tag: 4, ..m.clone() },
            Message { one_time: [8; 32], ..m.clone() },
            Message { payload: vec![2; 50], ..m.clone() },
        ] {
            assert_eq!(changed.check(now), Err(Refusal::LittleWork));
        }
    }

    #[test]
    fn work_grows_with_size_and_life_and_never_rises_with_age() {
        assert!(work(100, 0) < work(5000, 0) && work(100, 0) < work(100, 2 * DAY));
        let now = 1_800_000_000;
        let m = sample(now, 3 * DAY, 10);
        for later in [0, 60, DAY, 2 * DAY, 3 * DAY - 1] {
            assert_eq!(m.check(now + later), Ok(()));
        }
        // A phone whose clock runs a few minutes slow still gets through.
        assert_eq!(m.check(now - 500), Ok(()));
    }
}
