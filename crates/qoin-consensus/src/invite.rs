//! Invites for a later invite-only fork of a charter chain. Prototype: no block
//! rule uses this yet. See docs/GENESIS.md.
//!
//! The signatures are the invitation. The tone is a label anyone can reproduce,
//! so it never lets anybody in by itself.
use crate::{hash, take, Block, Hash, EMPTY, R};
use qoin_crypto::{check, lock, public, sign, Secret, ML};
use qoin_primitives::genesis::{carrier, Charter};
use std::collections::BTreeSet;

const KEY: usize = 2592;
const SIG: usize = 4627;

/// Network id of the invite-only fork. It differs from the parent chain's id,
/// so a payment signed on one side can't be replayed on the other.
pub fn fork_id(charter: &Charter, height: u64, last_open_block: &Hash) -> Hash {
    hash(&[b"QOIN/FORK/INVITE/1", &charter.network, &height.to_le_bytes(), last_open_block])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub member: Hash,
    /// Picked by the generator so the invite's own WAV lands on a wanted tone.
    pub serial: u64,
    /// First height at which the invite no longer works.
    pub expires: u64,
    /// (public key, signature), ascending by key lock.
    pub signatures: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Invite {
    /// The generator: always one of the nine tones, about nine tries.
    pub fn generate(fork: &Hash, member: Hash, tone: u8, expires: u64) -> R<Self> {
        if tone > 8 || member == EMPTY {
            return Err("pick one of the nine solfeggio tones and a real address");
        }
        let mut invite = Self { member, serial: 0, expires, signatures: vec![] };
        while invite.tone(fork) != tone {
            invite.serial += 1;
        }
        Ok(invite)
    }
    /// What the keys sign, and the wave seed of the invite's WAV. Public.
    pub fn seed(&self, fork: &Hash) -> Hash {
        hash(&[b"QOIN/INVITE/1", fork, &self.member, &self.serial.to_le_bytes(), &self.expires.to_le_bytes()])
    }
    pub fn tone(&self, fork: &Hash) -> u8 {
        carrier(&self.seed(fork))
    }
    pub fn add_signature(&mut self, fork: &Hash, sk: &Secret) -> R<()> {
        let key = public(ML, sk)?;
        let id = lock(ML, &key)?;
        let at = match self.signatures.binary_search_by_key(&Ok(id), |(k, _)| lock(ML, k)) {
            Ok(_) => return Err("this key already signed"),
            Err(at) => at,
        };
        let sig = sign(ML, sk, &self.seed(fork))?;
        self.signatures.insert(at, (key, sig));
        Ok(())
    }
    /// Accept only the charter's own keys, and enough of them.
    pub fn verify(&self, charter: &Charter, fork: &Hash, height: u64) -> R<()> {
        if charter.invite_threshold == 0 {
            return Err("this genesis named no invite keys");
        }
        if self.member == EMPTY || height >= self.expires {
            return Err("invite expired or empty");
        }
        if self.signatures.len() < usize::from(charter.invite_threshold) {
            return Err("not enough invite signatures");
        }
        let mut last = EMPTY;
        for (key, sig) in &self.signatures {
            let id = lock(ML, key)?;
            if id <= last || !charter.invite_keys.contains(&id) {
                return Err("signature from a key the genesis did not name");
            }
            check(ML, key, &self.seed(fork), sig)?;
            last = id;
        }
        Ok(())
    }
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = [&self.member[..], &self.serial.to_le_bytes(), &self.expires.to_le_bytes(), &[self.signatures.len() as u8]].concat();
        for (key, sig) in &self.signatures {
            out.extend_from_slice(key);
            out.extend_from_slice(sig);
        }
        out
    }
    pub fn parse(mut b: &[u8]) -> R<Self> {
        let (member, serial, expires) = (take(&mut b)?, u64::from_le_bytes(take(&mut b)?), u64::from_le_bytes(take(&mut b)?));
        let count = usize::from(take::<1>(&mut b)?[0]);
        if b.len() != count * (KEY + SIG) {
            return Err("invite size");
        }
        let signatures = b.chunks_exact(KEY + SIG).map(|c| (c[..KEY].to_vec(), c[KEY..].to_vec())).collect();
        Ok(Self { member, serial, expires, signatures })
    }
}

/// The rule the fork would add: everyone a block pays must have been invited.
pub fn admits(members: &BTreeSet<Hash>, b: &Block) -> R<()> {
    let paid = std::iter::once(b.miner)
        .chain(b.shares().iter().map(|s| s.owner))
        .chain(b.verifiers().iter().map(|v| v.owner));
    if paid.into_iter().all(|owner| members.contains(&owner)) { Ok(()) } else { Err("not invited") }
}
