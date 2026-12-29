//! The OPUS-REHEARSAL chain. Zero value.
//!
//! A lock is the hash of a one-time key and holds a balance. The first
//! signature from a lock empties it: payments go out, and whatever is left
//! rolls to `next`, the owner's next lock. The spent lock is retired for good,
//! and anything sent to it later follows the same path to its owner. So every
//! key signs at most once, and late or repeated payments are not lost.
//!
//! Two things are never private: who mined a block, and where its reward goes.
//! Payments may go through the optional private pool; see `pool`.
//!
//! 80% of a block goes to miners and 20% to Icelinkers, who play the last
//! block's tape again. Both are paid by work over the last 12 blocks, as in
//! `qoin_consensus::rewards`.
use crate::{hash, ots, pool, tape::Tape, Hash, R};
use borsh::{BorshDeserialize, BorshSerialize};
use qoin_consensus::rewards::{share_work, Window};
use qoin_primitives::{
    asert::{next_asert_target, TARGET_BLOCK_SPACING, U256},
    monetary,
};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const ATOMS: u64 = 100_000_000;
/// Coins per block follow the Wownero-like mQoin curve that OM-REHEARSAL also
/// uses (`monetary::fair`), up to the cap all of them share.
pub const CAP: u64 = monetary::MAX_SUPPLY_ATOMS;
/// Shares a block can carry, and Icelinker checks. More would slow down new
/// nodes, who test every one.
pub const MAX_PROOFS: usize = 8;
pub const MATURITY: u64 = 10;
pub const FEE_PER_BYTE: u64 = 10;
pub const MAX_IO: usize = 16;
pub const MAX_BLOCK: usize = 640 * 1024;
const MAX_POOL: usize = 1000;
const MAX_FUTURE: u64 = 120;
/// About 64 hashes per block to begin with. Easier than that, signed blocks
/// come faster than one Opus link can carry them.
const EASIEST: Hash = {
    let mut t = [0xff; 32];
    t[0] = 0x03;
    t
};

pub fn network() -> Hash {
    hash(&[b"FROZEN-OPUS/OPUS-REHEARSAL/v3/zero-value/300/172800/mqoin-curve/80-20/tape-b/lmots-w8/ml-dsa-87-miners/stark-pool"])
}

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Out {
    pub lock: Hash,
    pub atoms: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Body {
    pub from: Vec<Hash>,
    pub to: Vec<Out>,
    pub next: Hash,
    pub fee: u64,
    /// The private side; empty for ordinary payments. `spend` takes notes out
    /// of the pool that had `root`, and `notes` puts new ones in.
    pub root: Hash,
    pub spend: Vec<pool::Spent>,
    pub notes: Vec<pool::Note>,
}
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Tx {
    pub body: Body,
    pub sigs: Vec<ots::Signature>,
    /// One STARK for each private spend.
    pub proofs: Vec<Vec<u8>>,
}
impl Body {
    pub fn id(&self) -> Hash {
        hash(&[
            b"FROZEN-OPUS/TX/2",
            &network(),
            &borsh::to_vec(self).unwrap(),
        ])
    }
    /// An ordinary public payment. The caller sets the fee.
    pub fn public(from: Vec<Hash>, to: Vec<Out>, next: Hash) -> Self {
        Self {
            from,
            to,
            next,
            fee: 0,
            root: [0; 32],
            spend: vec![],
            notes: vec![],
        }
    }
    pub fn min_fee(&self) -> u64 {
        const SIG: usize = 16 + 32 + 34 * 32;
        let proofs = pool::weight(self.spend.len());
        (borsh::to_vec(self).unwrap().len() + 8 + self.from.len() * SIG + proofs) as u64
            * FEE_PER_BYTE
    }
}
impl Tx {
    pub fn id(&self) -> Hash {
        self.body.id()
    }
    /// Everything that can be checked without the chain.
    pub fn well_formed(&self) -> R<()> {
        let b = &self.body;
        if (b.from.is_empty() && b.spend.is_empty())
            || b.from.len() > MAX_IO
            || b.to.len() > MAX_IO
            || self.sigs.len() != b.from.len()
        {
            return Err("wrong number of inputs, outputs or signatures".into());
        }
        if b.from.iter().collect::<BTreeSet<_>>().len() != b.from.len() || b.from.contains(&b.next)
        {
            return Err("a lock is used twice".into());
        }
        if b.to.iter().any(|o| o.atoms == 0) {
            return Err("empty payment".into());
        }
        if b.fee < b.min_fee() {
            return Err(format!("the fee must be at least {}", b.min_fee()));
        }
        let id = b.id();
        if b.from
            .iter()
            .zip(&self.sigs)
            .any(|(l, s)| ots::recover(s, &id) != *l)
        {
            return Err("a signature doesn't open its lock".into());
        }
        pool::well_formed(&b.root, &b.spend, &b.notes, &self.proofs, &id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Header {
    pub height: u64,
    pub prev: Hash,
    pub time: u64,
    pub target: Hash,
    pub root: Hash,
    /// Where the reward goes. Always a public lock.
    pub miner: Hash,
    /// The public identity that must sign this block.
    pub by: Hash,
    pub nonce: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Block {
    pub header: Header,
    pub txs: Vec<Tx>,
    /// Work from the round before this one, which closed when `prev` was found.
    pub shares: Vec<Share>,
    pub checks: Vec<Check>,
    /// The miner's ML-DSA-87 key, named by `header.by`, and its signature.
    pub key: Vec<u8>,
    pub sig: Vec<u8>,
}
/// A block attempt that wasn't good enough for a block but shows work done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, BorshSerialize, BorshDeserialize)]
pub struct Share {
    pub miner: Hash,
    pub by: Hash,
    pub root: Hash,
    pub time: u64,
    pub nonce: u64,
}
/// An Icelinker's proof that it played the newest block's tape again. `note`
/// is any hash it wants on the chain, such as an AI receipt, or zeros.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, BorshSerialize, BorshDeserialize)]
pub struct Check {
    pub owner: Hash,
    pub note: Hash,
    pub nonce: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, BorshSerialize, BorshDeserialize)]
pub enum Proof {
    Share(Share),
    Check(Check),
}
impl From<&Header> for Share {
    fn from(h: &Header) -> Self {
        Self {
            miner: h.miner,
            by: h.by,
            root: h.root,
            time: h.time,
            nonce: h.nonce,
        }
    }
}
/// The search for the block after `parent`.
#[derive(Clone, Debug)]
pub struct Round {
    pub parent: Hash,
    pub height: u64,
    pub target: Hash,
    /// The parent's tape. There is none before the first block.
    pub tape: Option<Hash>,
}
impl Round {
    fn header(&self, s: &Share) -> Header {
        Header {
            height: self.height,
            prev: self.parent,
            time: s.time,
            target: self.target,
            root: s.root,
            miner: s.miner,
            by: s.by,
            nonce: s.nonce,
        }
    }
    /// Lower is better. `None` if the digest isn't worth a quarter of a block.
    pub fn draw(&self, digest: &Hash) -> Option<u64> {
        let d = u64::from_be_bytes(digest[..8].try_into().unwrap());
        let weight = share_work(weight(&self.target));
        (u128::from(d) * u128::from(weight) < 1 << 64).then_some(d)
    }
    fn test(&self, p: &Proof, pow: &mut Pow) -> R<u64> {
        let digest = match p {
            Proof::Share(s) => pow.digest(&self.header(s))?,
            Proof::Check(c) => pow.check(self, c)?,
        };
        self.draw(&digest)
            .ok_or_else(|| "a proof without enough work".into())
    }
}
impl Block {
    /// The miner's last step, once the nonce is right.
    pub fn sign(&mut self, signer: &[u8]) -> R<()> {
        self.key = qoin_crypto::public(qoin_crypto::ML, signer)?;
        self.sig = qoin_crypto::sign(qoin_crypto::ML, signer, &self.header.signed())?;
        Ok(())
    }
    fn signature(&self) -> R<()> {
        if crate::identity(&self.key) != self.header.by {
            return Err("the block names another miner".into());
        }
        qoin_crypto::check(qoin_crypto::ML, &self.key, &self.header.signed(), &self.sig)
            .map_err(|_| "the miner's signature doesn't hold".into())
    }
}
impl Header {
    fn signed(&self) -> Hash {
        hash(&[b"FROZEN-OPUS/MINED/1", &self.id()])
    }
    pub fn bytes(&self) -> Vec<u8> {
        [&network()[..], &borsh::to_vec(self).unwrap()].concat()
    }
    pub fn id(&self) -> Hash {
        hash(&[b"FROZEN-OPUS/BLOCK/2", &self.bytes()])
    }
    pub fn tape(&self) -> Hash {
        crate::tape::seed(&self.prev, &self.miner, &self.by)
    }
}
pub fn root(txs: &[Tx], shares: &[Share], checks: &[Check]) -> Hash {
    hash(&[
        b"FROZEN-OPUS/ROOT/2",
        &borsh::to_vec(&(txs, shares, checks)).unwrap(),
    ])
}

/// RandomX v2, from the existing qoin-pow crate, with this network's own seeds.
#[derive(Default)]
pub struct Pow {
    engine: Option<(u64, qoin_pow::Engine)>,
    /// The last tapes played: usually one to mine with and one to check.
    tapes: Vec<Tape>,
}
// SAFETY: a RandomX VM has no thread affinity; `Pow` is only used through `&mut`.
unsafe impl Send for Pow {}
impl Pow {
    pub fn digest(&mut self, h: &Header) -> R<Hash> {
        self.play(h.height, &h.tape(), &h.bytes())
    }
    pub fn check(&mut self, r: &Round, c: &Check) -> R<Hash> {
        let tape = r.tape.ok_or("there is no tape to check yet")?;
        let attempt = [
            b"FROZEN-OPUS/CHECK/1",
            &network()[..],
            &r.parent,
            &borsh::to_vec(c).unwrap(),
        ]
        .concat();
        self.play(r.height, &tape, &attempt)
    }
    fn play(&mut self, height: u64, tape: &Hash, attempt: &[u8]) -> R<Hash> {
        let era = height / 2048;
        if self.engine.as_ref().map(|e| e.0) != Some(era) {
            self.engine = None;
            let seed = hash(&[b"FROZEN-OPUS/SEED/1", &network(), &era.to_le_bytes()]);
            self.engine = Some((era, qoin_pow::Engine::new(&seed, false)?));
        }
        let i = match self.tapes.iter().position(|t| t.seed() == tape) {
            Some(i) => i,
            None => {
                if self.tapes.len() == 4 {
                    self.tapes.remove(0);
                }
                self.tapes.push(Tape::new(*tape));
                self.tapes.len() - 1
            }
        };
        let joined = self.tapes[i].join(attempt);
        Ok(self.engine.as_mut().unwrap().1.calculate(&joined))
    }
}
/// Expected hashes for a target, from its top 128 bits.
fn work(target: &Hash) -> u128 {
    u128::MAX / u128::from_be_bytes(target[..16].try_into().unwrap()).max(1)
}

/// The same, as `rewards` counts it.
fn weight(target: &Hash) -> u64 {
    work(target).clamp(2, u32::MAX.into()) as u64
}

/// Who holds what at one block.
#[derive(Clone, Default)]
pub struct State {
    balance: HashMap<Hash, u64>,
    retired: HashMap<Hash, Hash>,
    pending: BTreeMap<u64, Vec<(Hash, u64)>>,
    issued: u64,
    height: Option<u64>,
    pool: pool::Pool,
    /// Blocks mined by each public identity.
    miners: BTreeMap<Hash, u64>,
    /// The last 12 blocks' work, which splits the reward.
    window: Window,
    /// Work behind one proof from the round that just closed.
    share: u64,
    /// Hashes that Icelinkers put on the chain, and the block they are in.
    noted: HashMap<Hash, u64>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct LockInfo {
    pub atoms: u64,
    pub immature: u64,
    pub retired: bool,
}
impl State {
    /// Follow retired locks to the one that is live now. Each step goes to a
    /// lock that was live when it was named, so there are no loops.
    fn live(&self, mut l: Hash) -> Hash {
        while let Some(n) = self.retired.get(&l) {
            l = *n;
        }
        l
    }
    fn credit(&mut self, l: Hash, atoms: u64) {
        if atoms > 0 {
            *self.balance.entry(self.live(l)).or_default() += atoms; // can't pass CAP
        }
    }
    pub fn info(&self, l: &Hash) -> LockInfo {
        LockInfo {
            atoms: self.balance.get(l).copied().unwrap_or(0),
            immature: self
                .pending
                .values()
                .flatten()
                .filter(|p| self.live(p.0) == *l)
                .map(|p| p.1)
                .sum(),
            retired: self.retired.contains_key(l),
        }
    }
    pub fn pool(&self) -> &pool::Pool {
        &self.pool
    }
    pub fn miners(&self) -> &BTreeMap<Hash, u64> {
        &self.miners
    }
    pub fn issued(&self) -> u64 {
        self.issued
    }
    pub fn reward(&self) -> u64 {
        monetary::fair::subsidy_atoms(self.height.map_or(0, |h| h + 1), self.issued)
    }
    /// The block that holds this note.
    pub fn noted(&self, note: &Hash) -> Option<u64> {
        self.noted.get(note).copied()
    }
    /// Can this transaction be applied now? Returns what is left for `next`.
    fn check(&self, tx: &Tx) -> R<u64> {
        let b = &tx.body;
        if self.retired.contains_key(&b.next) {
            return Err("the next lock was already used".into());
        }
        self.pool.check(&b.root, &b.spend, &b.notes)?;
        let mut have = pool::atoms(b.spend.iter().map(|s| s.units));
        for l in &b.from {
            if self.retired.contains_key(l) {
                return Err("this lock was already spent".into());
            }
            have += self.balance.get(l).ok_or("nothing to spend on this lock")?;
        }
        let spend =
            b.to.iter()
                .map(|o| o.atoms)
                .chain([b.fee, pool::atoms(b.notes.iter().map(|n| n.units))])
                .try_fold(0, u64::checked_add)
                .ok_or("amount too large")?;
        have.checked_sub(spend)
            .ok_or_else(|| "not enough coins".into())
    }
    fn apply_tx(&mut self, tx: &Tx) -> R<()> {
        let rest = self.check(tx)?;
        for l in &tx.body.from {
            self.balance.remove(l);
            self.retired.insert(*l, tx.body.next);
        }
        for o in &tx.body.to {
            self.credit(o.lock, o.atoms);
        }
        self.credit(tx.body.next, rest);
        self.pool.apply(&tx.body.spend, &tx.body.notes)
    }
    /// Apply a whole block or leave the state untouched only by the caller's copy.
    fn apply(&mut self, b: &Block) -> R<()> {
        let h = b.header.height;
        if h != self.height.map_or(0, |x| x + 1) {
            return Err("wrong height".into());
        }
        for (l, a) in h
            .checked_sub(MATURITY)
            .and_then(|m| self.pending.remove(&m))
            .unwrap_or_default()
        {
            self.credit(l, a);
        }
        let mut fees = 0;
        for tx in &b.txs {
            self.apply_tx(tx)?;
            fees += tx.body.fee;
        }
        let reward = self.reward();
        self.issued += reward;
        let work = weight(&b.header.target);
        let paid = self.window.advance_with(
            b.header.miner,
            work,
            self.share.max(2),
            &b.shares.iter().map(|s| s.miner).collect::<Vec<_>>(),
            &b.checks.iter().map(|c| c.owner).collect::<Vec<_>>(),
            reward + fees,
        )?;
        self.share = share_work(work);
        self.pending.insert(h, paid.into_iter().collect());
        for c in b.checks.iter().filter(|c| c.note != [0; 32]) {
            self.noted.entry(c.note).or_insert(h);
        }
        self.height = Some(h);
        self.pool.seal_block();
        *self.miners.entry(b.header.by).or_default() += 1;
        Ok(())
    }
    #[cfg(test)]
    fn total(&self) -> u64 {
        self.balance.values().sum::<u64>()
            + self.pending.values().flatten().map(|p| p.1).sum::<u64>()
            + self.pool.atoms()
    }
}

struct Entry {
    block: Block,
    work: u128,
}
/// All known blocks, the best chain's state and the waiting transactions.
#[derive(Default)]
pub struct Ledger {
    blocks: HashMap<Hash, Entry>,
    bad: HashSet<Hash>,
    tip: Option<Hash>,
    state: State,
    pool: BTreeMap<Hash, Tx>,
    /// Waiting proofs with their draws, for the open round and the one that
    /// just closed.
    proofs: HashMap<Hash, BTreeMap<Proof, u64>>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Added {
    /// The best chain changed.
    Tip,
    Side,
    Known,
    /// Its parent isn't here yet.
    Orphan,
}
impl Ledger {
    pub fn tip(&self) -> Hash {
        self.tip.unwrap_or_else(network)
    }
    /// Number of blocks on the best chain.
    pub fn len(&self) -> u64 {
        self.state.height.map_or(0, |h| h + 1)
    }
    pub fn is_empty(&self) -> bool {
        self.tip.is_none()
    }
    pub fn work(&self) -> u128 {
        self.tip.map_or(0, |t| self.blocks[&t].work)
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn pool(&self) -> impl Iterator<Item = &Tx> {
        self.pool.values()
    }
    /// The chain ending at `id`, oldest first.
    fn path(&self, id: Hash) -> Vec<Hash> {
        let mut v = vec![];
        let mut at = id;
        while let Some(e) = self.blocks.get(&at) {
            v.push(at);
            at = e.block.header.prev;
        }
        v.reverse();
        v
    }
    fn target(&self, prev: Hash) -> Hash {
        let path = self.path(prev);
        let (Some(first), Some(last)) = (path.first(), path.last()) else {
            return EASIEST;
        };
        let (a, p) = (
            &self.blocks[first].block.header,
            &self.blocks[last].block.header,
        );
        let passed = (p.time - a.time) as i64 + TARGET_BLOCK_SPACING;
        let max = U256::from_be_bytes(EASIEST);
        next_asert_target(max, passed, p.height as i64, max).to_be_bytes()
    }
    /// The search that follows `parent`, if we know that block.
    pub fn round(&self, parent: Hash) -> Option<Round> {
        let h = self.blocks.get(&parent).map(|e| &e.block.header);
        if h.is_none() && parent != network() {
            return None;
        }
        Some(Round {
            parent,
            height: h.map_or(0, |h| h.height + 1),
            target: self.target(parent),
            tape: h.map(Header::tape),
        })
    }
    pub fn header(&self) -> Option<&Header> {
        self.tip.map(|t| &self.blocks[&t].block.header)
    }
    /// Keep a proof for the next block. Returns false if it is known, late or
    /// beaten by better ones, and an error if it is false.
    pub fn prove(&mut self, parent: Hash, p: Proof, pow: &mut Pow) -> R<bool> {
        let closed = self.header().map(|h| h.prev);
        if (parent != self.tip() && Some(parent) != closed)
            || self.proofs.get(&parent).is_some_and(|q| q.contains_key(&p))
        {
            return Ok(false);
        }
        let round = self.round(parent).ok_or("unknown round")?;
        let draw = round.test(&p, pow)?;
        let q = self.proofs.entry(parent).or_default();
        q.insert(p, draw);
        let same = |x: &Proof| std::mem::discriminant(x) == std::mem::discriminant(&p);
        let worst = q
            .iter()
            .filter(|x| same(x.0))
            .max_by_key(|x| x.1)
            .map(|x| *x.0);
        if q.keys().filter(|x| same(x)).count() > MAX_PROOFS {
            let worst = worst.expect("there are some");
            q.remove(&worst);
            return Ok(worst != p);
        }
        Ok(true)
    }
    /// The proofs waiting to go into the next block.
    fn waiting(&self) -> (Vec<Share>, Vec<Check>) {
        let (mut shares, mut checks) = (vec![], vec![]);
        let Some(won) = self.header() else {
            return (shares, checks);
        };
        for p in self
            .proofs
            .get(&won.prev)
            .into_iter()
            .flat_map(|q| q.keys())
        {
            match p {
                Proof::Share(s) if *s != Share::from(won) => shares.push(*s),
                Proof::Share(_) => {}
                Proof::Check(c) => checks.push(*c),
            }
        }
        (shares, checks)
    }
    /// A block's shares and checks belong to the round its parent closed.
    fn test_proofs(&self, b: &Block, pow: Option<&mut Pow>) -> R<()> {
        fn tidy<T: Ord>(v: &[T]) -> bool {
            v.len() <= MAX_PROOFS && v.windows(2).all(|w| w[0] < w[1])
        }
        if !tidy(&b.shares) || !tidy(&b.checks) {
            return Err("proofs out of order, repeated or too many".into());
        }
        if b.shares.is_empty() && b.checks.is_empty() {
            return Ok(());
        }
        let won = &self
            .blocks
            .get(&b.header.prev)
            .ok_or("no round has closed yet")?
            .block
            .header;
        if b.shares.contains(&Share::from(won)) {
            return Err("the last block is counted twice".into());
        }
        let Some(pow) = pow else { return Ok(()) };
        let round = self.round(won.prev).ok_or("unknown round")?;
        let shares = b.shares.iter().map(|s| Proof::Share(*s));
        for p in shares.chain(b.checks.iter().map(|c| Proof::Check(*c))) {
            round.test(&p, pow)?;
        }
        Ok(())
    }
    /// Add a block after checking its place, proof of work and contents.
    pub fn add(&mut self, block: Block, pow: &mut Pow, now: u64) -> R<Added> {
        self.insert(block, Some(pow), now)
    }
    /// Blocks from our own disk skip only the proof of work, which was checked on arrival.
    pub fn load(&mut self, block: Block) -> R<Added> {
        self.insert(block, None, u64::MAX - MAX_FUTURE)
    }
    fn insert(&mut self, block: Block, pow: Option<&mut Pow>, now: u64) -> R<Added> {
        let h = &block.header;
        let id = h.id();
        if self.blocks.contains_key(&id) {
            return Ok(Added::Known);
        }
        if self.bad.contains(&id) || self.bad.contains(&h.prev) {
            return Err("built on an invalid block".into());
        }
        let (height, time, base) = match self.blocks.get(&h.prev) {
            Some(p) => (p.block.header.height + 1, p.block.header.time, p.work),
            None if h.prev == network() => (0, 0, 0),
            None => return Ok(Added::Orphan),
        };
        if h.height != height
            || h.time < time
            || h.time > now + MAX_FUTURE
            || h.target != self.target(h.prev)
        {
            return Err("wrong height, time or difficulty".into());
        }
        let mut pow = pow;
        if let Some(pow) = &mut pow {
            if pow.digest(h)? > h.target {
                return Err("not enough proof of work".into());
            }
        }
        if borsh::to_vec(&block).unwrap().len() > MAX_BLOCK
            || root(&block.txs, &block.shares, &block.checks) != h.root
        {
            return Err("wrong size or transaction root".into());
        }
        block.signature()?;
        self.test_proofs(&block, pow)?;
        for tx in &block.txs {
            tx.well_formed()?;
        }
        let work = base.saturating_add(work(&h.target));
        self.blocks.insert(id, Entry { block, work });
        if work <= self.work() {
            return Ok(Added::Side);
        }
        self.switch(id)?;
        Ok(Added::Tip)
    }
    fn switch(&mut self, id: Hash) -> R<()> {
        let prev = self.blocks[&id].block.header.prev;
        let (mut state, todo) = if prev == self.tip() {
            (self.state.clone(), vec![id])
        } else {
            (State::default(), self.path(id))
        };
        for (n, b) in todo.iter().enumerate() {
            if let Err(e) = state.apply(&self.blocks[b].block) {
                // Everything from here up is worthless. Keep the old tip.
                for x in &todo[n..] {
                    self.blocks.remove(x);
                    self.bad.insert(*x);
                }
                return Err(e);
            }
        }
        self.state = state;
        self.tip = Some(id);
        let state = &self.state;
        self.pool.retain(|_, tx| state.check(tx).is_ok());
        self.proofs.retain(|r, _| *r == id || *r == prev);
        Ok(())
    }
    /// Accept a transaction for the next block. Returns false if it was already here.
    pub fn submit(&mut self, tx: Tx) -> R<bool> {
        let id = tx.id();
        if self.pool.contains_key(&id) {
            return Ok(false);
        }
        if self.pool.len() >= MAX_POOL {
            return Err("too many waiting transactions".into());
        }
        self.state.check(&tx)?;
        let clash = |p: &Tx| {
            p.body.from.iter().any(|l| tx.body.from.contains(l))
                || p.body
                    .spend
                    .iter()
                    .any(|s| tx.body.spend.iter().any(|t| t.nullifier == s.nullifier))
        };
        if self.pool.values().any(clash) {
            return Err("this lock or note already has a waiting payment".into());
        }
        tx.well_formed()?;
        self.pool.insert(id, tx);
        Ok(true)
    }
    /// An unsolved, unsigned block on the current tip.
    pub fn template(&self, miner: Hash, by: Hash, now: u64) -> Block {
        let mut state = self.state.clone();
        let (mut txs, mut size) = (vec![], 12288); // header, proofs, signature
        for tx in self.pool.values() {
            let n = borsh::to_vec(tx).unwrap().len();
            if size + n <= MAX_BLOCK && state.apply_tx(tx).is_ok() {
                size += n;
                txs.push(tx.clone());
            }
        }
        let (shares, checks) = self.waiting();
        let prev = self.tip();
        let floor = self.tip.map_or(0, |t| self.blocks[&t].block.header.time);
        let header = Header {
            height: self.len(),
            prev,
            time: now.max(floor),
            target: self.target(prev),
            root: root(&txs, &shares, &checks),
            miner,
            by,
            nonce: 0,
        };
        Block {
            header,
            txs,
            shares,
            checks,
            key: vec![],
            sig: vec![],
        }
    }
    /// Recent block ids, then ever wider steps, so a peer can find where we split.
    pub fn locator(&self) -> Vec<Hash> {
        let mut path = self.path(self.tip());
        path.reverse();
        let (mut v, mut at, mut step) = (vec![], 0, 1);
        while at < path.len() {
            v.push(path[at]);
            if v.len() > 8 {
                step *= 2;
            }
            at += step;
        }
        v
    }
    /// Blocks after the newest one the peer also has, up to about `limit` bytes but at least one.
    pub fn after(&self, locator: &[Hash], limit: usize) -> Vec<Block> {
        let path = self.path(self.tip());
        let known: HashSet<_> = locator.iter().collect();
        let from = path
            .iter()
            .rposition(|id| known.contains(id))
            .map_or(0, |i| i + 1);
        let (mut size, mut n) = (0, 0);
        path[from..]
            .iter()
            .map(|id| self.blocks[id].block.clone())
            .take_while(|b| {
                size += borsh::to_vec(b).unwrap().len();
                n += 1;
                n == 1 || size <= limit
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ots::Key;
    fn signer() -> &'static [u8] {
        static S: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        S.get_or_init(|| qoin_crypto::create(qoin_crypto::ML).unwrap().to_vec())
    }
    fn me() -> Hash {
        crate::identity(&qoin_crypto::public(qoin_crypto::ML, signer()).unwrap())
    }
    fn template(l: &Ledger, miner: Hash, now: u64) -> Block {
        let mut b = l.template(miner, me(), now);
        b.sign(signer()).unwrap();
        b
    }
    fn key(n: u8) -> Key {
        Key::from_seed([n; 32])
    }
    fn pay(keys: Vec<Key>, to: Vec<Out>, next: Hash) -> Tx {
        let mut body = Body::public(keys.iter().map(Key::lock).collect(), to, next);
        body.fee = body.min_fee();
        let id = body.id();
        Tx {
            body,
            sigs: keys.into_iter().map(|k| k.sign(&id)).collect(),
            proofs: vec![],
        }
    }
    /// Blocks in these tests skip RandomX; `real_proof_of_work` covers it.
    fn mine(l: &mut Ledger, miner: Hash, dt: u64) -> Block {
        let last = l
            .tip
            .map_or(1_800_000_000, |t| l.blocks[&t].block.header.time);
        let b = template(l, miner, last + dt);
        assert_eq!(l.load(b.clone()).unwrap(), Added::Tip);
        assert_eq!(
            l.state.total(),
            l.state.issued,
            "coins appeared or vanished"
        );
        b
    }
    fn funded() -> Ledger {
        let mut l = Ledger::default();
        mine(&mut l, key(1).lock(), 300);
        // Work counts for 12 blocks, and the last of it needs to mature.
        for _ in 0..11 + MATURITY {
            mine(&mut l, [9; 32], 300);
        }
        l
    }
    #[test]
    fn pay_rotate_and_follow() {
        let mut l = funded();
        let start = l.state.info(&key(1).lock()).atoms;
        assert!(start > 3_133_703_149 && l.state.info(&key(1).lock()).immature == 0);
        let tx = pay(
            vec![key(1)],
            vec![Out {
                lock: key(50).lock(),
                atoms: ATOMS,
            }],
            key(2).lock(),
        );
        let fee = tx.body.fee;
        assert!(l.submit(tx.clone()).unwrap());
        assert!(!l.submit(tx.clone()).unwrap());
        mine(&mut l, [9; 32], 300);
        assert_eq!(l.pool.len(), 0);
        assert_eq!(l.state.info(&key(50).lock()).atoms, ATOMS);
        assert_eq!(l.state.info(&key(2).lock()).atoms, start - ATOMS - fee);
        assert!(l.state.info(&key(1).lock()).retired);
        assert!(l.submit(tx).is_err(), "a payment can't be replayed");
        // A second payment to the used address still reaches its owner.
        let late = pay(
            vec![key(50)],
            vec![Out {
                lock: key(1).lock(),
                atoms: 1000,
            }],
            key(51).lock(),
        );
        l.submit(late).unwrap();
        mine(&mut l, [9; 32], 300);
        assert_eq!(
            l.state.info(&key(2).lock()).atoms,
            start - ATOMS - fee + 1000
        );
    }
    #[test]
    fn refuses_bad_transactions() {
        let mut l = funded();
        let to = |atoms| {
            vec![Out {
                lock: [5; 32],
                atoms,
            }]
        };
        let good = pay(vec![key(1)], to(5), key(2).lock());
        let mut t = good.clone();
        t.body.to[0].atoms = 6;
        assert!(l.submit(t).unwrap_err().contains("signature"));
        let mut t = good.clone();
        t.body.next = [8; 32];
        assert!(l.submit(t).unwrap_err().contains("signature"));
        assert!(l
            .submit(pay(vec![key(1)], to(CAP), key(2).lock()))
            .unwrap_err()
            .contains("not enough"));
        let over = vec![
            Out {
                lock: [5; 32],
                atoms: u64::MAX,
            },
            Out {
                lock: [6; 32],
                atoms: u64::MAX,
            },
        ];
        assert!(l
            .submit(pay(vec![key(1)], over, key(2).lock()))
            .unwrap_err()
            .contains("too large"));
        assert!(l
            .submit(pay(vec![key(3)], to(5), key(2).lock()))
            .unwrap_err()
            .contains("nothing"));
        assert!(l
            .submit(pay(vec![key(1)], to(5), key(1).lock()))
            .unwrap_err()
            .contains("twice"));
        assert!(l
            .submit(pay(vec![key(1), key(1)], to(5), key(2).lock()))
            .unwrap_err()
            .contains("twice"));
        l.submit(good).unwrap();
        assert!(l
            .submit(pay(vec![key(1)], to(9), key(4).lock()))
            .unwrap_err()
            .contains("already has"));
    }
    #[test]
    fn heavier_branch_wins_and_state_follows() {
        let mut a = funded();
        let mut b = Ledger::default();
        for x in a.after(&[], usize::MAX) {
            b.load(x).unwrap();
        }
        a.submit(pay(
            vec![key(1)],
            vec![Out {
                lock: [5; 32],
                atoms: 77,
            }],
            key(2).lock(),
        ))
        .unwrap();
        mine(&mut a, [9; 32], 300);
        assert_eq!(a.state.info(&[5; 32]).atoms, 77);
        let split = b.locator();
        mine(&mut b, [10; 32], 300);
        mine(&mut b, [10; 32], 300);
        let new = b.after(&split, usize::MAX);
        assert_eq!(new.len(), 2);
        assert_eq!(a.load(new[1].clone()).unwrap(), Added::Orphan);
        assert_eq!(a.load(new[0].clone()).unwrap(), Added::Side);
        assert_eq!(a.load(new[1].clone()).unwrap(), Added::Tip);
        assert_eq!(a.tip(), b.tip());
        assert_eq!(a.state.info(&[5; 32]).atoms, 0);
        assert!(!a.state.info(&key(1).lock()).retired);
        assert_eq!(a.state.total(), a.state.issued);
    }
    #[test]
    fn invalid_block_keeps_old_tip() {
        let mut l = funded();
        let tip = l.tip();
        let tx = pay(vec![key(77)], vec![], key(2).lock()); // spends nothing it has
        let mut b = template(&l, [9; 32], 2_000_000_000);
        b.txs.push(tx);
        assert!(
            l.load(b.clone()).is_err(),
            "root must cover the transactions"
        );
        b.header.root = root(&b.txs, &[], &[]);
        assert!(l.load(b.clone()).unwrap_err().contains("signature"));
        b.sign(signer()).unwrap();
        assert!(l.load(b.clone()).is_err());
        assert_eq!(l.tip(), tip);
        assert!(l.load(b).unwrap_err().contains("invalid"));
        let mut b = template(&l, [9; 32], 2_000_000_000);
        b.header.target = [0xff; 32];
        assert!(l.load(b).is_err());
        mine(&mut l, [9; 32], 1);
    }
    #[test]
    fn difficulty_reacts() {
        let mut l = Ledger::default();
        for _ in 0..60 {
            mine(&mut l, [9; 32], 1);
        }
        let fast = l.target(l.tip());
        assert!(fast < EASIEST);
        for _ in 0..5 {
            mine(&mut l, [9; 32], 6000);
        }
        assert!(l.target(l.tip()) > fast);
    }
    #[test]
    fn real_proof_of_work() {
        let (mut l, mut pow) = (Ledger::default(), Pow::default());
        let mut b = template(&l, [9; 32], 1_800_000_000);
        while pow.digest(&b.header).unwrap() > b.header.target {
            b.header.nonce += 1;
        }
        let mut bad = b.clone();
        while pow.digest(&bad.header).unwrap() <= bad.header.target {
            bad.header.nonce += 1;
        }
        b.sign(signer()).unwrap();
        assert!(l
            .add(bad, &mut pow, 1_800_000_000)
            .unwrap_err()
            .contains("proof of work"));
        assert!(
            l.add(b.clone(), &mut pow, 1_700_000_000).is_err(),
            "from the future"
        );
        assert_eq!(l.add(b, &mut pow, 1_800_000_000).unwrap(), Added::Tip);
    }
    fn solve(l: &Ledger, pow: &mut Pow, parent: Hash, mut c: Check) -> Check {
        let r = l.round(parent).unwrap();
        while r.draw(&pow.check(&r, &c).unwrap()).is_none() {
            c.nonce += 1;
        }
        c
    }
    #[test]
    fn miners_get_eighty_and_icelinkers_twenty() {
        let (mut l, mut pow) = (Ledger::default(), Pow::default());
        let c = |owner: u8, note: u8| Check {
            owner: [owner; 32],
            note: [note; 32],
            nonce: 0,
        };
        assert!(
            l.prove(network(), Proof::Check(c(5, 0)), &mut pow).is_err(),
            "no tape before the first block"
        );
        // Someone else's near miss for block 0.
        let mut near = l.template([2; 32], me(), 1_800_000_000).header;
        let r = l.round(network()).unwrap();
        while r.draw(&pow.digest(&near).unwrap()).is_none() {
            near.nonce += 1;
        }
        let share = Proof::Share(Share::from(&near));
        assert!(l.prove(network(), share, &mut pow).unwrap());
        assert!(!l.prove(network(), share, &mut pow).unwrap(), "only once");
        mine(&mut l, [1; 32], 300);
        // Checks of block 0's tape, made while block 1 is being mined.
        let zero = l.tip();
        for (owner, note) in [(5, 0), (6, 77)] {
            let p = Proof::Check(solve(&l, &mut pow, zero, c(owner, note)));
            assert!(l.prove(zero, p, &mut pow).unwrap());
        }
        let b1 = mine(&mut l, [1; 32], 300);
        assert_eq!((b1.shares.len(), b1.checks.len()), (1, 0));
        // Block weight 64, share weight 16, over two blocks: 128 to 16.
        let (got, total) = (
            |n: u8| l.state.info(&[n; 32]).immature,
            |h| monetary::fair::curve_atoms(h),
        );
        assert_eq!(total(0), 3_133_703_149);
        // Splitting whole atoms can move one either way.
        let near = |a: u64, b: u64| a.abs_diff(b) <= 1;
        assert!(near(got(2), total(1) * 4 / 5 / 9));
        assert_eq!(l.state.noted(&[77; 32]), None);
        let b2 = l.template([1; 32], me(), 1_900_000_000);
        assert_eq!((b2.shares.len(), b2.checks.len()), (0, 2));

        // A false or misplaced proof spoils a block. Checked with real RandomX.
        let mut bad = b2.clone();
        while l
            .round(zero)
            .and_then(|r| r.draw(&pow.check(&r, &bad.checks[0]).unwrap()))
            .is_some()
        {
            bad.checks[0].nonce += 1;
        }
        let test = |l: &Ledger, b: &Block, pow: &mut Pow| l.test_proofs(b, Some(pow));
        assert!(test(&l, &bad, &mut pow).unwrap_err().contains("work"));
        let mut bad = b2.clone();
        bad.checks.swap(0, 1);
        assert!(test(&l, &bad, &mut pow).unwrap_err().contains("order"));
        let mut bad = b2.clone();
        bad.shares.push(Share::from(&b1.header));
        assert!(test(&l, &bad, &mut pow).unwrap_err().contains("twice"));
        test(&l, &b2, &mut pow).unwrap();

        mine(&mut l, [1; 32], 300);
        let got = |n: u8| l.state.info(&[n; 32]).immature;
        assert_eq!(got(5) + got(6), total(2) / 5);
        assert!(near(got(5), total(2) / 10));
        assert_eq!(l.state.noted(&[77; 32]), Some(2));
        assert_eq!(l.state.noted(&[0; 32]), None);
        // The window keeps paying them, and the next block can't replay them.
        let b3 = mine(&mut l, [1; 32], 300);
        assert!(b3.checks.is_empty());
        let got = |n: u8| l.state.info(&[n; 32]).immature;
        let both = got(5) + got(6);
        assert_eq!(both, total(2) / 5 + total(3) / 5);
        let late = Proof::Check(solve(&l, &mut pow, zero, c(5, 0)));
        assert!(
            !l.prove(zero, late, &mut pow).unwrap(),
            "that round is over"
        );
    }
    #[test]
    fn a_block_that_came_second_is_a_share() {
        let (mut l, mut pow) = (Ledger::default(), Pow::default());
        let solve = |l: &Ledger, miner: u8, pow: &mut Pow| {
            let mut b = l.template([miner; 32], me(), 1_800_000_000);
            while pow.digest(&b.header).unwrap() > b.header.target {
                b.header.nonce += 1;
            }
            b.sign(signer()).unwrap();
            b
        };
        let (first, second) = (solve(&l, 1, &mut pow), solve(&l, 2, &mut pow));
        let now = 1_800_000_000;
        assert_eq!(l.add(first.clone(), &mut pow, now).unwrap(), Added::Tip);
        assert_eq!(l.add(second.clone(), &mut pow, now).unwrap(), Added::Side);
        for b in [&first, &second] {
            let p = Proof::Share(Share::from(&b.header));
            assert!(l.prove(network(), p, &mut pow).unwrap());
        }
        let next = solve(&l, 1, &mut pow);
        assert_eq!(next.shares, [Share::from(&second.header)], "not the winner");
        assert_eq!(l.add(next, &mut pow, now).unwrap(), Added::Tip);
        assert!(l.state.info(&[2; 32]).immature > 0);
    }
    #[test]
    fn best_proofs_stay() {
        let (mut l, mut pow) = (Ledger::default(), Pow::default());
        mine(&mut l, [1; 32], 300);
        let tip = l.tip();
        let mut c = Check {
            owner: [5; 32],
            note: [0; 32],
            nonce: 0,
        };
        for _ in 0..MAX_PROOFS + 4 {
            c = solve(&l, &mut pow, tip, c);
            l.prove(tip, Proof::Check(c), &mut pow).unwrap();
            c.nonce += 1;
        }
        assert_eq!(l.proofs[&tip].len(), MAX_PROOFS);
    }
    #[test]
    fn blocks_name_and_sign_their_miner() {
        let mut l = funded();
        assert_eq!(l.state.miners()[&me()], MATURITY + 12);
        let good = template(&l, [9; 32], 2_000_000_000);
        let other = qoin_crypto::create(qoin_crypto::ML).unwrap();
        let mut b = good.clone();
        b.sign(&other).unwrap();
        assert!(l.load(b).unwrap_err().contains("another miner"));
        let mut b = good.clone();
        b.header.miner = [8; 32]; // steal the reward
        assert!(l.load(b).unwrap_err().contains("signature"));
        let mut b = good.clone();
        b.sig = vec![];
        assert!(l.load(b).is_err());
        // The bad copies above don't block the real one.
        assert_eq!(l.load(good).unwrap(), Added::Tip);
    }

    fn view(l: &Ledger) -> pool::View {
        let p = l.state.pool();
        pool::View::new(p.notes.clone(), p.spent_list.clone(), &p.root()).unwrap()
    }
    fn note(seed: u8, units: u32) -> pool::Note {
        pool::Note {
            commitment: pool::commitment(&[seed; 32]),
            units,
        }
    }
    fn take(l: &Ledger, seed: u8, to: Vec<Out>, notes: Vec<pool::Note>, next: Hash) -> Tx {
        let v = view(l);
        let m = v.mine(&[([seed; 32], pool::commitment(&[seed; 32]))]);
        let mut body = Body {
            root: v.root(),
            spend: m
                .iter()
                .map(|m| pool::Spent {
                    nullifier: m.nullifier,
                    units: m.units,
                })
                .collect(),
            notes,
            ..Body::public(vec![], to, next)
        };
        body.fee = body.min_fee();
        let id = body.id();
        Tx {
            body,
            sigs: vec![],
            proofs: m.iter().map(|m| v.prove(m, &id).unwrap()).collect(),
        }
    }
    fn hide(l: &mut Ledger, notes: Vec<pool::Note>) {
        let mut body = Body::public(vec![key(1).lock()], vec![], key(2).lock());
        body.notes = notes;
        body.fee = body.min_fee();
        let id = body.id();
        l.submit(Tx {
            body,
            sigs: vec![key(1).sign(&id)],
            proofs: vec![],
        })
        .unwrap();
        mine(l, [9; 32], 300);
    }
    #[test]
    fn private_coins_move_and_leave_once() {
        let mut l = funded();
        hide(&mut l, vec![note(20, 50), note(21, 50), note(22, 10)]);
        assert_eq!(l.state.pool.atoms(), 11 * ATOMS);
        // Private to private: 5 coins become 2 + 2 for someone else, the rest comes out.
        let tx = take(&l, 20, vec![], vec![note(30, 20), note(31, 20)], [70; 32]);
        let bytes = borsh::to_vec(&tx).unwrap();
        for public in [pool::commitment(&[20; 32]), key(1).lock(), key(2).lock()] {
            assert!(!bytes.windows(32).any(|w| w == public), "names its source");
        }
        l.submit(tx.clone()).unwrap();
        // A second spend of the same note, first while waiting and then after it is mined.
        let twice = take(&l, 20, vec![], vec![note(32, 20)], [71; 32]);
        assert_eq!(twice.body.spend, tx.body.spend, "one note, one nullifier");
        assert!(l.submit(twice.clone()).unwrap_err().contains("already has"));
        mine(&mut l, [9; 32], 300);
        assert!(l
            .submit(twice.clone())
            .unwrap_err()
            .contains("already spent"));
        let tip = l.tip();
        let mut b = l.template([9; 32], me(), 2_000_000_000);
        b.txs.push(twice);
        b.header.root = root(&b.txs, &b.shares, &b.checks);
        b.sign(signer()).unwrap();
        assert!(l.load(b).unwrap_err().contains("already spent"));
        assert_eq!(l.tip(), tip);
        assert_eq!(l.state.pool.atoms(), 10 * ATOMS);
        // The receiver takes it out to a public lock.
        let out = Out {
            lock: [72; 32],
            atoms: ATOMS,
        };
        l.submit(take(&l, 30, vec![out], vec![], [73; 32])).unwrap();
        mine(&mut l, [9; 32], 300);
        assert_eq!(l.state.info(&[72; 32]).atoms, ATOMS);
    }
    #[test]
    fn forged_private_spends_are_refused() {
        let mut l = funded();
        hide(&mut l, vec![note(20, 50), note(21, 50)]);
        let out = |lock: u8, atoms| {
            vec![Out {
                lock: [lock; 32],
                atoms,
            }]
        };
        let good = take(&l, 20, out(5, ATOMS), vec![], [70; 32]);
        good.well_formed().unwrap();
        let mut forged: Vec<(&str, Tx)> = vec![];
        let mut add = |why, f: &dyn Fn(&mut Tx)| {
            let mut t = good.clone();
            f(&mut t);
            forged.push((why, t));
        };
        add("redirected payment", &|t| t.body.to[0].lock = [6; 32]);
        add("redirected change", &|t| t.body.next = [6; 32]);
        add("lower fee", &|t| t.body.fee -= 1);
        add("bigger note", &|t| t.body.spend[0].units = 100);
        add("made-up nullifier", &|t| {
            t.body.spend[0].nullifier = [1; 32]
        });
        add("no proof", &|t| t.proofs.clear());
        add("same note twice", &|t| {
            t.body.spend.push(t.body.spend[0].clone());
            t.proofs.push(t.proofs[0].clone());
            t.body.fee = t.body.min_fee();
        });
        add("second spelling of the nullifier", &|t| {
            let n = &mut t.body.spend[0].nullifier;
            let x = u32::from_le_bytes(n[..4].try_into().unwrap());
            n[..4].copy_from_slice(&x.wrapping_add(0x7f00_0001).to_le_bytes());
        });
        add("odd note value", &|t| t.body.notes = vec![note(40, 3)]);
        for (why, t) in forged {
            assert!(l.submit(t.clone()).is_err(), "{why}");
            let mut b = l.template([9; 32], me(), 2_000_000_000);
            b.txs = vec![t];
            b.header.root = root(&b.txs, &b.shares, &b.checks);
            b.sign(signer()).unwrap();
            assert!(l.load(b).is_err(), "{why}, straight into a block");
        }
        // A valid proof can't take out more than its note holds, or use a foreign root.
        let much = take(&l, 20, out(5, 5 * ATOMS), vec![], [70; 32]);
        assert!(l.submit(much).unwrap_err().contains("not enough"));
        let mut b = Ledger::default();
        for x in l
            .after(&[], usize::MAX)
            .into_iter()
            .take(12 + MATURITY as usize)
        {
            b.load(x).unwrap();
        }
        hide(&mut b, vec![note(20, 10), note(25, 200)]);
        let foreign = take(&b, 25, out(5, 15 * ATOMS), vec![], [70; 32]);
        assert_eq!(l.submit(foreign).unwrap_err(), pool::UNKNOWN_ROOT);
        l.submit(good).unwrap();
        mine(&mut l, [9; 32], 300);
    }
    #[test]
    fn a_reorganization_undoes_the_pool_too() {
        let mut a = funded();
        let mut b = Ledger::default();
        for x in a.after(&[], usize::MAX) {
            b.load(x).unwrap();
        }
        let split = b.locator();
        hide(&mut a, vec![note(20, 50)]);
        assert_eq!(a.state.pool.atoms(), 5 * ATOMS);
        mine(&mut b, [10; 32], 300);
        mine(&mut b, [10; 32], 300);
        for x in b.after(&split, usize::MAX) {
            a.load(x).unwrap();
        }
        assert_eq!(a.tip(), b.tip());
        assert_eq!(a.state.pool.atoms(), 0);
        assert!(a.state.pool.notes.is_empty());
        assert_eq!(a.state.total(), a.state.issued);
    }
}
