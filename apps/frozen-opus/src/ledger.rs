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
use crate::{hash, ots, pool, Hash, R};
use borsh::{BorshDeserialize, BorshSerialize};
use qoin_primitives::asert::{next_asert_target, TARGET_BLOCK_SPACING, U256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const ATOMS: u64 = 100_000_000;
pub const CAP: u64 = 3_300_000_008_241_991;
/// Smooth CryptoNote-style emission: each block pays 2^-20 of what is left.
const EMISSION_SHIFT: u32 = 20;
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
    hash(&[b"FROZEN-OPUS/OPUS-REHEARSAL/v2/zero-value/300/172800/shift-20/lmots-w8/ml-dsa-87-miners/stark-pool"])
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
    /// The miner's ML-DSA-87 key, named by `header.by`, and its signature.
    pub key: Vec<u8>,
    pub sig: Vec<u8>,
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
}
pub fn root(txs: &[Tx]) -> Hash {
    hash(&[b"FROZEN-OPUS/ROOT/1", &borsh::to_vec(txs).unwrap()])
}

/// RandomX v2, from the existing qoin-pow crate, with this network's own seeds.
#[derive(Default)]
pub struct Pow(Option<(u64, qoin_pow::Engine)>);
// SAFETY: a RandomX VM has no thread affinity; `Pow` is only used through `&mut`.
unsafe impl Send for Pow {}
impl Pow {
    pub fn digest(&mut self, h: &Header) -> R<Hash> {
        let era = h.height / 2048;
        if self.0.as_ref().map(|e| e.0) != Some(era) {
            self.0 = None;
            let seed = hash(&[b"FROZEN-OPUS/SEED/1", &network(), &era.to_le_bytes()]);
            self.0 = Some((era, qoin_pow::Engine::new(&seed, false)?));
        }
        Ok(self.0.as_mut().unwrap().1.calculate(&h.bytes()))
    }
}
/// Expected hashes for a target, from its top 128 bits.
fn work(target: &Hash) -> u128 {
    u128::MAX / u128::from_be_bytes(target[..16].try_into().unwrap()).max(1)
}

/// Who holds what at one block.
#[derive(Clone, Default)]
pub struct State {
    balance: HashMap<Hash, u64>,
    retired: HashMap<Hash, Hash>,
    pending: BTreeMap<u64, (Hash, u64)>,
    issued: u64,
    height: Option<u64>,
    pool: pool::Pool,
    /// Blocks mined by each public identity.
    miners: BTreeMap<Hash, u64>,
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
        (CAP - self.issued) >> EMISSION_SHIFT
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
        if let Some((l, a)) = h
            .checked_sub(MATURITY)
            .and_then(|m| self.pending.remove(&m))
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
        self.pending.insert(h, (b.header.miner, reward + fees));
        self.height = Some(h);
        self.pool.seal_block();
        *self.miners.entry(b.header.by).or_default() += 1;
        Ok(())
    }
    #[cfg(test)]
    fn total(&self) -> u64 {
        self.balance.values().sum::<u64>()
            + self.pending.values().map(|p| p.1).sum::<u64>()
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
        if let Some(pow) = pow {
            if pow.digest(h)? > h.target {
                return Err("not enough proof of work".into());
            }
        }
        if borsh::to_vec(&block).unwrap().len() > MAX_BLOCK || root(&block.txs) != h.root {
            return Err("wrong size or transaction root".into());
        }
        block.signature()?;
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
        let (mut txs, mut size) = (vec![], 8192); // header and signature
        for tx in self.pool.values() {
            let n = borsh::to_vec(tx).unwrap().len();
            if size + n <= MAX_BLOCK && state.apply_tx(tx).is_ok() {
                size += n;
                txs.push(tx.clone());
            }
        }
        let prev = self.tip();
        let floor = self.tip.map_or(0, |t| self.blocks[&t].block.header.time);
        let header = Header {
            height: self.len(),
            prev,
            time: now.max(floor),
            target: self.target(prev),
            root: root(&txs),
            miner,
            by,
            nonce: 0,
        };
        Block {
            header,
            txs,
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
        for _ in 0..MATURITY {
            mine(&mut l, [9; 32], 300);
        }
        l
    }
    #[test]
    fn pay_rotate_and_follow() {
        let mut l = funded();
        let start = l.state.info(&key(1).lock()).atoms;
        assert_eq!(start, CAP >> 20);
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
        b.header.root = root(&b.txs);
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
    #[test]
    fn blocks_name_and_sign_their_miner() {
        let mut l = funded();
        assert_eq!(l.state.miners()[&me()], MATURITY + 1);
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
        b.header.root = root(&b.txs);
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
            b.header.root = root(&b.txs);
            b.sign(signer()).unwrap();
            assert!(l.load(b).is_err(), "{why}, straight into a block");
        }
        // A valid proof can't take out more than its note holds, or use a foreign root.
        let much = take(&l, 20, out(5, 5 * ATOMS), vec![], [70; 32]);
        assert!(l.submit(much).unwrap_err().contains("not enough"));
        let mut b = Ledger::default();
        for x in l.after(&[], usize::MAX).into_iter().take(11) {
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
