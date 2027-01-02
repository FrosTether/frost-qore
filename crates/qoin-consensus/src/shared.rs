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
    let ok = if fair_network(net) { usize::from(tone) < SOLFEGGIO.len() } else { tone == NO_TONE };
    if ok { Ok(()) } else { Err("quaron block: it plays none of the nine solfeggio tones") }
}

/// The proof's lottery draw, if it meets the share target. Lower is better.
fn winning_draw(digest: &Hash, weight: u64) -> Option<u64> {
    let draw = u64::from_be_bytes(digest[..8].try_into().unwrap());
    (u128::from(draw) < (1u128 << 64) / u128::from(weight)).then_some(draw)
}

/// Proofs waiting for the next block. When more arrive than fit, the lowest
/// draws stay. Draws are uniform, so places go in proportion to work done and
/// not to whoever has the fastest connection. Node policy, not consensus.
#[derive(Clone, Debug)]
pub struct Queue<T>(std::collections::BTreeMap<T, u64>);

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<T: Ord + Copy> Queue<T> {
    pub fn contains(&self, proof: &T) -> bool {
        self.0.contains_key(proof)
    }
    /// Returns false when the queue is full of better draws.
    pub fn offer(&mut self, proof: T, draw: u64, limit: usize) -> bool {
        if self.0.len() >= limit {
            let Some((&worst, &d)) = self.0.iter().max_by_key(|(p, d)| (**d, **p)) else { return false };
            if draw >= d {
                return false;
            }
            self.0.remove(&worst);
        }
        self.0.insert(proof, draw);
        true
    }
    pub fn list(&self) -> Vec<T> {
        self.0.keys().copied().collect()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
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
        Ok(self.draw_on(net, parent, height, bits, worker)?.is_some())
    }
    /// As `valid_on`, with the winning draw for ranking.
    pub fn draw_on(
        &self,
        net: Hash,
        parent: Hash,
        height: u64,
        bits: u64,
        worker: &mut Worker,
    ) -> R<Option<u64>> {
        if self.owner == EMPTY {
            return Err("empty share owner");
        }
        if !shared_network(net) {
            return Err("not a shared-reward network");
        }
        check_tone(net, self.tone)?;
        let root = if fair_network(net) {
            hash(&[b"QOIN/SHARE/2", &net, &self.owner, &[self.tone]])
        } else {
            hash(&[b"QOIN/SHARE/1", &net, &self.owner])
        };
        let challenge = TapeAHeader {
            magic: if net == om_id() { OM_MAGIC } else { fair_net_magic(net) },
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
        Ok(winning_draw(&digest, weight))
    }
}

/// A verifier attestation (OM-REHEARSAL only): proof that the owner rebuilt
/// the parent block's five-minute sine, bound to a share-difficulty RandomX
/// proof so fake verifiers cost real work. An owner may add several proofs; the
/// node part is split by proofs found over the last 12 blocks (see rewards.rs).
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
        Ok(self.draw_on(net, parent, parent_sine, height, bits, worker)?.is_some())
    }
    /// As `valid_on`, with the winning draw for ranking.
    pub fn draw_on(&self, net: Hash, parent: Hash, parent_sine: Hash, height: u64, bits: u64, worker: &mut Worker) -> R<Option<u64>> {
        if self.owner == EMPTY {
            return Err("empty verifier owner");
        }
        if !fair_network(net) {
            return Err("verifiers are only on OM-REHEARSAL");
        }
        if height == 0 || parent_sine == EMPTY {
            return Err("no parent sine to verify");
        }
        let challenge = TapeAHeader {
            magic: fair_net_magic(net),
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
        Ok(winning_draw(&digest, weight))
    }
}

fn canonical_verifiers(v: &[Verify]) -> R<()> {
    if v.len() > MAX_VERIFIERS
        || v.iter().any(|x| x.owner == EMPTY)
        || v.windows(2).any(|w| w[0] >= w[1])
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
            tone: if fair_magic(magic) { take::<1>(b)?[0] } else { NO_TONE },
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
            if fair_magic(self.h.magic) {
                out.push(s.tone);
            }
        }
        out
    }
    pub fn verifiers(&self) -> &[Verify] {
        &self.verifiers
    }
    pub(super) fn verifier_bytes(&self) -> Vec<u8> {
        if !fair_magic(self.h.magic) {
            return vec![];
        }
        let mut out = vec![self.verifiers.len() as u8];
        for v in &self.verifiers {
            out.extend_from_slice(&v.owner);
            out.extend_from_slice(&v.nonce.to_le_bytes());
        }
        out
    }
    /// Sorted by owner then nonce; the same proof never counts twice.
    pub fn include_verifiers(&mut self, mut v: Vec<Verify>) -> R<()> {
        if !fair_magic(self.h.magic) || self.salt != EMPTY {
            return Err("expected an unsealed fair-launch template");
        }
        v.sort_unstable();
        v.dedup();
        canonical_verifiers(&v)?;
        self.verifiers = v;
        self.h.tx_merkle_root = self.base_root(&self.wave_network());
        Ok(())
    }
    /// Record the solfeggio the winner's wallet was made under (OM-REHEARSAL).
    pub fn set_tone(&mut self, tone: u8) -> R<()> {
        if !fair_magic(self.h.magic) || self.salt != EMPTY {
            return Err("expected an unsealed fair-launch template");
        }
        check_tone(self.wave_network(), tone)?;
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
        if !fair_network(self.net) {
            return Err("verifiers off this network");
        }
        canonical_verifiers(&b.verifiers)?;
        let job = self.proof_job()?.ok_or("no closed search to verify")?;
        let sine = if job.wave == EMPTY { EMPTY } else { sine_digest(&job.wave) };
        for v in &b.verifiers {
            if !v.valid_on(self.net, job.parent, sine, job.height, job.bits, worker)? {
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
        if b.shares.is_empty() {
            return Ok(());
        }
        let job = self.proof_job()?.ok_or("no closed search to share")?;
        for s in &b.shares {
            if !s.valid_on(self.net, job.parent, job.height, job.bits, worker)? {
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
    fn full_queue_keeps_the_best_draws() {
        let mut q = Queue::default();
        for (proof, draw) in [(1, 50), (2, 90), (3, 70)] {
            assert!(q.offer(proof, draw, 3));
        }
        assert!(!q.offer(4, 95, 3));
        assert!(q.offer(5, 10, 3));
        assert_eq!(q.list(), vec![1, 3, 5]);
    }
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
    fn seal(b: &mut Block, worker: &mut Worker) {
        b.seal([3; 32], qoin_primitives::tape_b::WaveHalf::full(b.wave_seed(), false));
        while !worker.valid(&b.h, &rehearsal_id()).unwrap() {
            b.h.nonce += 1;
        }
    }
    /// Seal the next rehearsal block, toned 528 Hz, and apply it.
    fn step(s: &State, worker: &mut Worker, shares: Vec<Share>, verifiers: Vec<Verify>) -> R<(Block, State)> {
        let mut b = s.template([1; 32], None, 1798761600 + 300 * s.next)?;
        b.set_tone(4)?;
        b.include_shares(shares)?;
        b.include_verifiers(verifiers)?;
        seal(&mut b, worker);
        let parsed = Block::parse(&b.bytes())?;
        assert_eq!(parsed.bytes(), b.bytes());
        let next = s.verify(&parsed, worker)?;
        Ok((parsed, next))
    }
    fn find_verify(s: &State, sine: Hash, owner: Hash, mut nonce: u64, worker: &mut Worker) -> Verify {
        let bits = s.bits().unwrap();
        loop {
            let v = Verify { owner, nonce };
            if v.valid_on(s.net, s.parent, sine, s.next, bits, worker).unwrap() { return v; }
            nonce += 1;
        }
    }
    fn find_share(s: &State, owner: Hash, tone: u8, worker: &mut Worker) -> Share {
        let mut share = Share { owner, nonce: 0, tone };
        while !share.valid_on(s.net, s.parent, s.next, s.bits().unwrap(), worker).unwrap() {
            share.nonce += 1;
        }
        share
    }
    #[test]
    fn icelinkers_take_twenty_percent_by_proofs() {
        let mut worker = Worker::default();
        let s0 = State::new(rehearsal_id());
        // Genesis has no parent sine and no closed search, so nothing can attest to it.
        assert_eq!(s0.parent_sine(), EMPTY);
        assert!(step(&s0, &mut worker, vec![], vec![Verify { owner: [5; 32], nonce: 0 }]).is_err());
        let (b0, s1) = step(&s0, &mut worker, vec![], vec![]).unwrap();
        assert_eq!(s1.parent_sine(), sine_digest(&b0.wave_seed()));
        // Found while block 1 is being made, paid by block 2.
        let sine = s1.parent_sine();
        let one = find_verify(&s1, sine, [5; 32], 0, &mut worker);
        let two = find_verify(&s1, sine, [5; 32], one.nonce + 1, &mut worker);
        let other = find_verify(&s1, sine, [6; 32], 0, &mut worker);
        assert!(step(&s1, &mut worker, vec![], vec![one]).is_err());
        let (b1, s2) = step(&s1, &mut worker, vec![], vec![]).unwrap();
        // A proof made against the wrong sine does not count.
        let mut wrong = find_verify(&s1, [9; 32], [7; 32], 0, &mut worker);
        while wrong.valid_on(s1.net, s1.parent, sine, s1.next, s1.bits().unwrap(), &mut worker).unwrap() {
            wrong = find_verify(&s1, [9; 32], [7; 32], wrong.nonce + 1, &mut worker);
        }
        assert_eq!(step(&s2, &mut worker, vec![], vec![wrong]).err(), Some("invalid verifier proof"));
        // The same proof twice counts once; two different ones count twice.
        let (b2, s3) = step(&s2, &mut worker, vec![], vec![two, one, one, other]).unwrap();
        assert_eq!(b2.verifiers().len(), 3);
        let fifth = b2.payout / 5;
        let pay = |b: &Block, s: &State, o: u8| s.coins.get(&b.reward_id([o; 32])).map_or(0, |c| c.value);
        assert!((pay(&b2, &s3, 5) as i64 - (fifth * 2 / 3) as i64).abs() <= 1);
        assert_eq!(pay(&b2, &s3, 5) + pay(&b2, &s3, 6), fifth);
        // They can't be replayed into the next block, but the window still pays them.
        assert!(step(&s3, &mut worker, vec![], vec![one]).is_err());
        let (b3, s4) = step(&s3, &mut worker, vec![], vec![]).unwrap();
        assert_eq!(pay(&b3, &s4, 5) + pay(&b3, &s4, 6), b3.payout / 5);
        assert_eq!(s4.issued, b0.payout + b1.payout + b2.payout + b3.payout);
        assert_eq!((b0.payout, b1.payout), (1_337_013_370, 1_337_013_370));
        // The held 15% is issued but is nobody's coin.
        assert_eq!((s4.training, s4.audit), (4 * 133_701_337, 4 * 66_850_668));
        assert_eq!(s4.coins.values().map(|c| c.value).sum::<u64>(), s4.issued - s4.training - s4.audit);
    }
    #[test]
    fn listeners_are_paid_for_the_round_they_mined_in() {
        let mut worker = Worker::default();
        let s0 = State::new(rehearsal_id());
        // A share must name one of the nine tones, and the tone is bound to its proof.
        let nine = Share { owner: [2; 32], nonce: 0, tone: 9 };
        assert!(nine.valid_on(s0.net, s0.parent, 0, s0.bits().unwrap(), &mut worker).is_err());
        let (_, s1) = step(&s0, &mut worker, vec![], vec![]).unwrap();
        // Test difficulty is low enough for a proof to fit two rounds by luck. Use one that fits only the first.
        let mut share = find_share(&s0, [2; 32], 7, &mut worker);
        while !share.valid_on(s0.net, s0.parent, 0, s0.bits().unwrap(), &mut worker).unwrap()
            || share.valid_on(s1.net, s1.parent, 1, s1.bits().unwrap(), &mut worker).unwrap()
        {
            share.nonce += 1;
        }
        // Too early for the block being made, and paid by the one after.
        assert!(step(&s0, &mut worker, vec![share], vec![]).is_err());
        let (b1, s2) = step(&s1, &mut worker, vec![share], vec![]).unwrap();
        assert!(s2.coins.contains_key(&b1.reward_id([2; 32])));
        assert!(step(&s2, &mut worker, vec![share], vec![]).is_err());
        assert_eq!((b1.tone, b1.shares()[0].tone), (4, 7));
        assert_eq!(SOLFEGGIO[usize::from(b1.tone)], 528);
        // Changing a recorded tone after mining breaks the block.
        let mut moved = b1.clone();
        moved.tone = 5;
        assert!(s1.verify(&moved, &mut worker).is_err());
        // Header 104, winner 32, payout 8, salt 32, count 1, owner 32, nonce 8: share tone.
        let mut raw = b1.bytes();
        assert_eq!((raw[217], raw[218]), (7, 4));
        raw[217] = 1;
        assert!(s1.verify(&Block::parse(&raw).unwrap(), &mut worker).is_err());
        // The winner's tone is required on this network, and carried on no other.
        let mut untoned = s0.template([1; 32], None, 1798761600).unwrap();
        assert!(untoned.set_tone(9).is_err());
        seal(&mut untoned, &mut worker);
        assert!(s0.verify(&untoned, &mut worker).is_err());
        assert!(check_tone(om_id(), 4).is_err());
        assert!(check_tone(om_id(), NO_TONE).is_ok());
    }
    #[test]
    fn a_full_block_fits_the_size_limit() {
        let record = crate::recovery::BYTES.max(7334);
        assert!(104 + 32 + 8 + 32 + 1 + MAX_SHARES * 41 + 1 + 1 + MAX_VERIFIERS * 40 + record <= MAX_BLOCK_BYTES);
    }
}
