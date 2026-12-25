use super::*;
use rewards::{share_work, MAX_SHARES, MAX_VERIFIERS};

/// A lower-difficulty RandomX proof for one parent, height and payout lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Share {
    pub owner: Hash,
    pub nonce: u64,
    /// OM-REHEARSAL: index 0..=8 of the solfeggio the payout wallet was made
    /// under (174..963 Hz), bound into the share's proof. NO_TONE elsewhere.
    pub tone: u8,
}

/// The nine solfeggio tones a FrostHum wallet can be made under.
pub const SOLFEGGIO: [u16; 9] = [174, 285, 396, 417, 528, 639, 741, 852, 963];
/// Marks a share or block with no recorded tone (non-rehearsal networks).
pub const NO_TONE: u8 = 0xff;

/// Rehearsal mints must carry a valid tone; other networks must carry none.
pub fn check_tone(net: Hash, tone: u8) -> R<()> {
    let ok = if net == rehearsal_id() { usize::from(tone) < SOLFEGGIO.len() } else { tone == NO_TONE };
    if ok { Ok(()) } else { Err("pick one of the nine solfeggio tones") }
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
        check_tone(net, self.tone)?;
        let root = if net == rehearsal_id() {
            hash(&[b"QOIN/SHARE/2", &net, &self.owner, &[self.tone]])
        } else {
            hash(&[b"QOIN/SHARE/1", &net, &self.owner])
        };
        let challenge = TapeAHeader {
            magic: if net == om_id() { OM_MAGIC } else { REHEARSAL_MAGIC },
            protocol_version: 2,
            active_suite_flags: ML,
            height,
            prev_block_id: parent,
            timestamp: 0,
            compact_target_u64: bits,
            tx_merkle_root: root,
            nonce: self.nonce,
        };
        let weight = share_work(work(bits).ok_or("share target")?);
        let digest = worker.digest(&challenge, &net)?;
        let draw = u64::from_be_bytes(digest[..8].try_into().unwrap());
        Ok(u128::from(draw) < (1u128 << 64) / u128::from(weight))
    }
}

/// A verifier attestation (OM-REHEARSAL only): proof that the owner rebuilt
/// the parent block's five-minute sine, bound to a share-difficulty RandomX
/// proof so fake verifiers cost real work. A block's verifiers split its 20%.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Verify {
    pub owner: Hash,
    pub nonce: u64,
}

/// SHA3 digest of the whole canonical waveform of a block's tape (its wave seed).
pub fn sine_digest(wave_seed: &Hash) -> Hash {
    qoin_primitives::tape_b::pcm_digest(wave_seed)
}

impl Verify {
    /// parent_sine is sine_digest of the parent block's wave seed.
    pub fn valid_on(&self, net: Hash, parent: Hash, parent_sine: Hash, height: u64, bits: u64, worker: &mut Worker) -> R<bool> {
        if self.owner == EMPTY {
            return Err("empty verifier owner");
        }
        if net != rehearsal_id() {
            return Err("verifiers are only on OM-REHEARSAL");
        }
        if height == 0 || parent_sine == EMPTY {
            return Err("no parent sine to verify");
        }
        let challenge = TapeAHeader {
            magic: REHEARSAL_MAGIC,
            protocol_version: 2,
            active_suite_flags: ML,
            height,
            prev_block_id: parent,
            timestamp: 0,
            compact_target_u64: bits,
            tx_merkle_root: hash(&[b"QOIN/VERIFY/1", &net, &self.owner, &parent_sine]),
            nonce: self.nonce,
        };
        let weight = share_work(work(bits).ok_or("verify target")?);
        let digest = worker.digest(&challenge, &net)?;
        let draw = u64::from_be_bytes(digest[..8].try_into().unwrap());
        Ok(u128::from(draw) < (1u128 << 64) / u128::from(weight))
    }
}

fn canonical_verifiers(v: &[Verify]) -> R<()> {
    if v.len() > MAX_VERIFIERS
        || v.iter().any(|x| x.owner == EMPTY)
        || v.windows(2).any(|w| w[0].owner >= w[1].owner)
    {
        return Err("noncanonical verifiers");
    }
    Ok(())
}

pub(super) fn parse_verifiers(b: &mut &[u8]) -> R<Vec<Verify>> {
    let count = usize::from(take::<1>(b)?[0]);
    if count > MAX_VERIFIERS {
        return Err("too many verifiers");
    }
    let mut v = Vec::with_capacity(count);
    for _ in 0..count {
        v.push(Verify { owner: take(b)?, nonce: u64::from_le_bytes(take(b)?) });
    }
    canonical_verifiers(&v)?;
    Ok(v)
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

pub(super) fn parse(b: &mut &[u8], magic: [u8; 4]) -> R<Vec<Share>> {
    let count = usize::from(take::<1>(b)?[0]);
    if count > MAX_SHARES {
        return Err("too many shares");
    }
    let mut shares = Vec::with_capacity(count);
    for _ in 0..count {
        shares.push(Share {
            owner: take(b)?,
            nonce: u64::from_le_bytes(take(b)?),
            tone: if magic == REHEARSAL_MAGIC { take::<1>(b)?[0] } else { NO_TONE },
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
            if self.h.magic == REHEARSAL_MAGIC {
                out.push(s.tone);
            }
        }
        out
    }
    pub fn verifiers(&self) -> &[Verify] {
        &self.verifiers
    }
    pub(super) fn verifier_bytes(&self) -> Vec<u8> {
        if self.h.magic != REHEARSAL_MAGIC {
            return vec![];
        }
        let mut out = vec![self.verifiers.len() as u8];
        for v in &self.verifiers {
            out.extend_from_slice(&v.owner);
            out.extend_from_slice(&v.nonce.to_le_bytes());
        }
        out
    }
    /// One attestation per owner; sorted by owner.
    pub fn include_verifiers(&mut self, mut v: Vec<Verify>) -> R<()> {
        if self.h.magic != REHEARSAL_MAGIC || self.salt != EMPTY {
            return Err("expected unsealed OM-REHEARSAL template");
        }
        v.sort_unstable();
        v.dedup_by(|a, b| a.owner == b.owner);
        canonical_verifiers(&v)?;
        self.verifiers = v;
        self.h.tx_merkle_root = self.base_root(&self.wave_network());
        Ok(())
    }
    /// Record the solfeggio the winner's wallet was made under (OM-REHEARSAL).
    pub fn set_tone(&mut self, tone: u8) -> R<()> {
        if self.h.magic != REHEARSAL_MAGIC || self.salt != EMPTY {
            return Err("expected unsealed OM-REHEARSAL template");
        }
        check_tone(rehearsal_id(), tone)?;
        self.tone = tone;
        self.h.tx_merkle_root = self.base_root(&self.wave_network());
        Ok(())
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
    /// Digest of the parent block's sine, for verifier challenges (EMPTY at genesis).
    pub fn parent_sine(&self) -> Hash {
        if self.parent_wave == EMPTY { EMPTY } else { sine_digest(&self.parent_wave) }
    }
    pub(super) fn check_verifiers(&self, b: &Block, worker: &mut Worker) -> R<()> {
        if b.verifiers.is_empty() {
            return Ok(());
        }
        if self.net != rehearsal_id() {
            return Err("verifiers off this network");
        }
        canonical_verifiers(&b.verifiers)?;
        let (bits, sine) = (self.bits()?, self.parent_sine());
        for v in &b.verifiers {
            if !v.valid_on(self.net, self.parent, sine, self.next, bits, worker)? {
                return Err("invalid verifier proof");
            }
        }
        Ok(())
    }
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
            tone: NO_TONE,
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
    #[test]
    fn rehearsal_verifiers_take_twenty_percent() {
        let start = State::new(rehearsal_id());
        let mut worker = Worker::default();
        let seal = |b: &mut Block, worker: &mut Worker, net: &Hash| {
            b.seal([3; 32], qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false));
            while !worker.valid(&b.h, net).unwrap() {
                b.h.nonce += 1;
            }
        };
        // Genesis has no parent sine, so no verifier can attest to it.
        assert_eq!(start.parent_sine(), EMPTY);
        let mut g = start.template([1; 32], None, 1798761600).unwrap();
        g.set_tone(7).unwrap();
        let mut early = g.clone();
        early.include_verifiers(vec![Verify { owner: [5; 32], nonce: 0 }]).unwrap();
        seal(&mut early, &mut worker, &start.net);
        assert!(start.verify(&early, &mut worker).is_err());
        seal(&mut g, &mut worker, &start.net);
        let s1 = start.verify(&Block::parse(&g.bytes()).unwrap(), &mut worker).unwrap();
        assert_eq!(s1.parent_sine(), sine_digest(&g.wave_seed()));

        let mut b = s1.template([1; 32], None, 1798761600 + 300).unwrap();
        b.set_tone(4).unwrap();
        let bits = s1.bits().unwrap();
        let mut v = Verify { owner: [5; 32], nonce: 0 };
        while !v.valid_on(s1.net, s1.parent, s1.parent_sine(), s1.next, bits, &mut worker).unwrap() {
            v.nonce += 1;
        }
        // A proof made against the wrong sine does not count.
        let mut wrong = Verify { owner: [6; 32], nonce: 0 };
        while !wrong.valid_on(s1.net, s1.parent, [9; 32], s1.next, bits, &mut worker).unwrap() {
            wrong.nonce += 1;
        }
        let mut bad = b.clone();
        bad.include_verifiers(vec![v, wrong]).unwrap();
        seal(&mut bad, &mut worker, &s1.net);
        if !wrong.valid_on(s1.net, s1.parent, s1.parent_sine(), s1.next, bits, &mut worker).unwrap() {
            assert_eq!(s1.verify(&bad, &mut worker).err(), Some("invalid verifier proof"));
        }
        b.include_verifiers(vec![v, v]).unwrap();
        assert_eq!(b.verifiers().len(), 1);
        seal(&mut b, &mut worker, &s1.net);
        let parsed = Block::parse(&b.bytes()).unwrap();
        assert_eq!(parsed.bytes(), b.bytes());
        let s2 = s1.verify(&parsed, &mut worker).unwrap();
        let fifth = parsed.payout / 5;
        assert_eq!(s2.coins[&parsed.reward_id([5; 32])].value, fifth);
        let miner: u64 = s2.coins.values().filter(|c| c.owner == [1; 32]).map(|c| c.value).sum();
        assert_eq!(miner + fifth, g.payout + parsed.payout);
    }
    #[test]
    fn rehearsal_records_each_mints_solfeggio() {
        let start = State::new(rehearsal_id());
        let mut worker = Worker::default();
        let bits = start.bits().unwrap();
        // A share must name one of the nine tones, and the tone is bound to its proof.
        let mut share = Share { owner: [2; 32], nonce: 0, tone: 9 };
        assert!(share.valid_on(start.net, start.parent, 0, bits, &mut worker).is_err());
        share.tone = 7;
        while !share.valid_on(start.net, start.parent, 0, bits, &mut worker).unwrap() {
            share.nonce += 1;
        }
        let mut b = start.template([1; 32], None, 1798761600).unwrap();
        b.include_shares(vec![share]).unwrap();
        assert!(b.set_tone(9).is_err());
        let mut untoned = b.clone();
        b.set_tone(4).unwrap();
        for blk in [&mut b, &mut untoned] {
            blk.seal([3; 32], qoin_primitives::tape_b::WaveHalf::full(blk.wave_seed(), false));
            while !worker.valid(&blk.h, &start.net).unwrap() {
                blk.h.nonce += 1;
            }
        }
        // The winner's tone is required on this network.
        assert!(start.verify(&untoned, &mut worker).is_err());
        let parsed = Block::parse(&b.bytes()).unwrap();
        assert_eq!((parsed.tone, parsed.shares()[0].tone), (4, 7));
        assert_eq!(SOLFEGGIO[usize::from(parsed.tone)], 528);
        start.verify(&parsed, &mut worker).unwrap();
        // Changing a recorded tone after mining breaks the block.
        let mut moved = parsed.clone();
        moved.tone = 5;
        assert!(start.verify(&moved, &mut worker).is_err());
        // Header 104, winner 32, payout 8, salt 32, count 1, owner 32, nonce 8: share tone.
        let mut raw = parsed.bytes();
        assert_eq!((raw[217], raw[218]), (7, 4));
        raw[217] = 1;
        assert!(start.verify(&Block::parse(&raw).unwrap(), &mut worker).is_err());
        // Other networks carry no tone.
        assert!(check_tone(om_id(), 4).is_err());
        assert!(check_tone(om_id(), NO_TONE).is_ok());
    }
}
