use super::*;
use rewards::{share_work, MAX_SHARES};

/// A lower-difficulty RandomX proof for one parent, height and payout lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Share {
    pub owner: Hash,
    pub nonce: u64,
}

impl Share {
    pub fn valid(&self, parent: Hash, height: u64, bits: u64, worker: &mut Worker) -> R<bool> {
        self.valid_on(om_id(), parent, height, bits, worker)
    }
    /// Check a share on a shared-reward network (OM anchor or private rehearsal).
    pub fn valid_on(
        &self,
        net: Hash,
        parent: Hash,
        height: u64,
        bits: u64,
        worker: &mut Worker,
    ) -> R<bool> {
        if self.owner == EMPTY {
            return Err("empty share owner");
        }
        if !shared_network(net) {
            return Err("not a shared-reward network");
        }
        let challenge = TapeAHeader {
            magic: if net == om_id() { OM_MAGIC } else { REHEARSAL_MAGIC },
            protocol_version: 2,
            active_suite_flags: ML,
            height,
            prev_block_id: parent,
            timestamp: 0,
            compact_target_u64: bits,
            tx_merkle_root: hash(&[b"QOIN/SHARE/1", &net, &self.owner]),
            nonce: self.nonce,
        };
        let weight = share_work(work(bits).ok_or("share target")?);
        let digest = worker.digest(&challenge, &net)?;
        let draw = u64::from_be_bytes(digest[..8].try_into().unwrap());
        Ok(u128::from(draw) < (1u128 << 64) / u128::from(weight))
    }
}

fn canonical(shares: &[Share]) -> R<()> {
    if shares.len() > MAX_SHARES
        || shares.iter().any(|s| s.owner == EMPTY)
        || shares.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("noncanonical shares");
    }
    Ok(())
}

pub(super) fn parse(b: &mut &[u8]) -> R<Vec<Share>> {
    let count = usize::from(take::<1>(b)?[0]);
    if count > MAX_SHARES {
        return Err("too many shares");
    }
    let mut shares = Vec::with_capacity(count);
    for _ in 0..count {
        shares.push(Share {
            owner: take(b)?,
            nonce: u64::from_le_bytes(take(b)?),
        });
    }
    canonical(&shares)?;
    Ok(shares)
}

impl Block {
    pub fn shares(&self) -> &[Share] {
        &self.shares
    }
    pub(super) fn share_bytes(&self) -> Vec<u8> {
        if !shared_magic(self.h.magic) {
            return vec![];
        }
        let mut out = vec![self.shares.len() as u8];
        for s in &self.shares {
            out.extend_from_slice(&s.owner);
            out.extend_from_slice(&s.nonce.to_le_bytes());
        }
        out
    }
    pub fn include_shares(&mut self, mut shares: Vec<Share>) -> R<()> {
        if !shared_magic(self.h.magic) || self.salt != EMPTY {
            return Err("expected unsealed OM template");
        }
        shares.sort_unstable();
        canonical(&shares)?;
        self.shares = shares;
        self.h.tx_merkle_root = self.base_root(&self.wave_network());
        Ok(())
    }
    pub fn reward_id(&self, owner: Hash) -> Hash {
        hash(&[
            b"QOIN/SHARED/OUTPUT/1",
            &self.wave_network(),
            &self.h.block_id(),
            &owner,
        ])
    }
    /// Public visual cue, never an entropy source or fork-choice input.
    pub fn reveal(&self) -> u64 {
        let h = hash(&[b"QOIN/FROSTSYNC/REVEAL/1", &self.h.block_id()]);
        u64::from_be_bytes(h[..8].try_into().unwrap())
    }
}

impl State {
    pub(super) fn check_shares(&self, b: &Block, worker: &mut Worker) -> R<()> {
        if !shared_network(self.net) {
            return if b.shares.is_empty() {
                Ok(())
            } else {
                Err("legacy shares")
            };
        }
        canonical(&b.shares)?;
        let bits = self.bits()?;
        for s in &b.shares {
            if !s.valid_on(self.net, self.parent, self.next, bits, worker)? {
                return Err("invalid share proof");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_block_replay() {
        let start = State::new(om_id());
        let mut worker = Worker::default();
        let mut b = start.template([1; 32], None, 1798761600).unwrap();
        let seed = b.wave_seed();
        let mut proof = Share {
            owner: [2; 32],
            nonce: 0,
        };
        while !proof
            .valid(start.parent, 0, start.bits().unwrap(), &mut worker)
            .unwrap()
        {
            proof.nonce += 1;
        }
        assert!(b.include_shares(vec![proof, proof]).is_err());
        assert!(b.include_shares(vec![proof; 33]).is_err());
        b.include_shares(vec![proof]).unwrap();
        assert_ne!(seed, b.wave_seed());
        let mut bad = b.clone();
        while proof
            .valid(start.parent, 0, start.bits().unwrap(), &mut worker)
            .unwrap()
        {
            proof.nonce += 1;
        }
        bad.include_shares(vec![proof]).unwrap();
        assert!(start.check_shares(&bad, &mut worker).is_err());
        b.seal(
            [3; 32],
            qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false),
        );
        while !worker.valid(&b.h, &start.net).unwrap() {
            b.h.nonce += 1;
        }
        let parsed = Block::parse(&b.bytes()).unwrap();
        assert_eq!(parsed.bytes(), b.bytes());
        assert_eq!(parsed.reveal(), b.reveal());
        let paid = start.verify(&parsed, &mut worker).unwrap();
        assert_eq!(paid.issued, 1_337_013_370);
        assert_eq!(paid.coins.len(), 2);
        for owner in [[1; 32], [2; 32]] {
            let coin = &paid.coins[&parsed.reward_id(owner)];
            assert_eq!((coin.owner, coin.unlock), (owner, 60));
        }
        assert!(paid.verify(&parsed, &mut worker).is_err());
        assert!(start.coins.is_empty());
        let mut corrupt = parsed.bytes();
        corrupt[177] ^= 1;
        assert!(start
            .verify(&Block::parse(&corrupt).unwrap(), &mut worker)
            .is_err());
    }
}
