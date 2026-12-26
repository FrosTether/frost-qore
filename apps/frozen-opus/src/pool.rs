//! The optional private pool.
//!
//! Coins enter as notes of fixed values and leave with a proof that says only
//! "some unspent note of this value is mine". Amounts moving in and out stay
//! public; which note was spent, and who holds it, don't. The pool knows how
//! many coins it holds, so even a broken proof couldn't create new ones.
use crate::{
    proof::{self, Digest, Statement, DEPTH, MAX_PROOF},
    Hash, R,
};
use borsh::{BorshDeserialize, BorshSerialize};
use p3_field::PrimeCharacteristicRing;
use std::collections::HashSet;

/// Smallest note: 0.1 coin.
pub const UNIT: u64 = 10_000_000;
/// Note values, in units: 0.1 to 1000 coins. Few values means more notes look alike.
pub const VALUES: [u32; 13] = [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000];
pub const MAX_SPEND: usize = 3;
pub const MAX_NOTES: usize = 32;

/// A note being created. Only the holder of the secret behind `commitment` can spend it.
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Note {
    pub commitment: Hash,
    pub units: u32,
}
/// A note being spent.
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct Spent {
    pub nullifier: Hash,
    pub units: u32,
}
pub fn atoms(units: impl IntoIterator<Item = u32>) -> u64 {
    units.into_iter().map(|u| u64::from(u) * UNIT).sum()
}
/// Split an amount into note values, largest first. Returns what doesn't fit
/// in notes. Uses at most half the notes of a transaction, so change fits next to a payment.
pub fn split(mut atoms: u64) -> (Vec<u32>, u64) {
    let mut v = vec![];
    for u in VALUES.iter().rev() {
        while atoms >= u64::from(*u) * UNIT && v.len() < MAX_NOTES / 2 {
            atoms -= u64::from(*u) * UNIT;
            v.push(*u);
        }
    }
    (v, atoms)
}
impl Note {
    fn leaf(&self) -> R<Digest> {
        if !VALUES.contains(&self.units) {
            return Err("that isn't a note value".into());
        }
        Ok(proof::leaf(
            &proof::from_bytes(&self.commitment)?,
            self.units,
        ))
    }
}
/// Everything about a transaction's private side that needs no chain.
pub fn well_formed(
    root: &Hash,
    spend: &[Spent],
    notes: &[Note],
    proofs: &[Vec<u8>],
    tx: &Hash,
) -> R<()> {
    if spend.len() > MAX_SPEND || notes.len() > MAX_NOTES || proofs.len() != spend.len() {
        return Err("wrong number of notes or proofs".into());
    }
    if spend.is_empty() && *root != [0; 32] {
        return Err("a root without a private spend".into());
    }
    for n in notes {
        let _ = n.leaf()?;
    }
    let mut seen = HashSet::new();
    if !spend.iter().all(|s| seen.insert(s.nullifier)) {
        return Err("a note is spent twice".into());
    }
    if spend.iter().any(|s| !VALUES.contains(&s.units)) {
        return Err("that isn't a note value".into());
    }
    for (s, p) in spend.iter().zip(proofs) {
        let st = Statement {
            root: proof::from_bytes(root)?,
            nullifier: proof::from_bytes(&s.nullifier)?,
            value: s.units,
            tx: *tx,
        };
        proof::verify(&st, p)?;
    }
    Ok(())
}
/// Bytes a private spend may add to a transaction, for its fee.
pub fn weight(spends: usize) -> usize {
    spends * (MAX_PROOF + 4)
}

fn empty() -> [Digest; DEPTH + 1] {
    let mut e = [[proof::F::ZERO; 8]; DEPTH + 1];
    for k in 0..DEPTH {
        e[k + 1] = proof::node(&e[k], &e[k]);
    }
    e
}
/// An append-only Merkle tree, kept as its right edge.
#[derive(Clone)]
struct Tree {
    edge: Vec<Digest>,
    empty: [Digest; DEPTH + 1],
    len: u32,
}
impl Default for Tree {
    fn default() -> Self {
        let empty = empty();
        Self {
            edge: empty[..DEPTH].to_vec(),
            empty,
            len: 0,
        }
    }
}
impl Tree {
    fn push(&mut self, leaf: Digest) -> R<()> {
        if self.len >> DEPTH != 0 {
            return Err("the private pool is full".into());
        }
        let mut at = leaf;
        for k in 0..DEPTH {
            if self.len >> k & 1 == 0 {
                self.edge[k] = at;
                break;
            }
            at = proof::node(&self.edge[k], &at);
        }
        self.len += 1;
        Ok(())
    }
    fn root(&self) -> Digest {
        let mut at = self.empty[0];
        for k in 0..DEPTH {
            at = if self.len >> k & 1 == 1 {
                proof::node(&self.edge[k], &at)
            } else {
                proof::node(&at, &self.empty[k])
            };
        }
        at
    }
}

/// The pool's side of the chain state.
#[derive(Clone, Default)]
pub struct Pool {
    tree: Tree,
    roots: HashSet<Hash>,
    spent: HashSet<Hash>,
    /// The same nullifiers in order, for wallets that catch up.
    pub spent_list: Vec<Hash>,
    pub notes: Vec<Note>,
    atoms: u64,
}
impl Pool {
    pub fn atoms(&self) -> u64 {
        self.atoms
    }
    pub fn root(&self) -> Hash {
        proof::to_bytes(&self.tree.root())
    }
    pub fn check(&self, root: &Hash, spend: &[Spent], notes: &[Note]) -> R<()> {
        if self.notes.len() + notes.len() > 1 << DEPTH {
            return Err("the private pool is full".into());
        }
        if spend.is_empty() {
            return Ok(());
        }
        if !self.roots.contains(root) {
            return Err(UNKNOWN_ROOT.into());
        }
        if spend.iter().any(|s| self.spent.contains(&s.nullifier)) {
            return Err("this private note was already spent".into());
        }
        if atoms(spend.iter().map(|s| s.units)) > self.atoms {
            return Err("the private pool doesn't hold that much".into());
        }
        Ok(())
    }
    /// Call after `check`.
    pub fn apply(&mut self, spend: &[Spent], notes: &[Note]) -> R<()> {
        for s in spend {
            self.spent.insert(s.nullifier);
            self.spent_list.push(s.nullifier);
        }
        self.atoms = self
            .atoms
            .checked_sub(atoms(spend.iter().map(|s| s.units)))
            .ok_or("the private pool doesn't hold that much")?;
        for n in notes {
            self.tree.push(n.leaf()?)?;
            self.notes.push(n.clone());
        }
        self.atoms += atoms(notes.iter().map(|n| n.units));
        Ok(())
    }
    /// Notes can be spent once the block that made them is in the chain.
    pub fn seal_block(&mut self) {
        let r = self.root();
        self.roots.insert(r);
    }
}
pub const UNKNOWN_ROOT: &str = "the private pool never had that root";

/// A wallet's own copy of the pool. It asks a node for all of it, because
/// asking about single notes would tell the node which ones it holds.
pub struct View {
    notes: Vec<Note>,
    spent: HashSet<Hash>,
    levels: Vec<Vec<Digest>>,
    empty: [Digest; DEPTH + 1],
}
impl View {
    pub fn new(notes: Vec<Note>, spent: Vec<Hash>, root: &Hash) -> R<Self> {
        let empty = empty();
        let mut levels = vec![notes.iter().map(Note::leaf).collect::<R<Vec<_>>>()?];
        for k in 0..DEPTH {
            let up = levels[k]
                .chunks(2)
                .map(|c| proof::node(&c[0], c.get(1).unwrap_or(&empty[k])))
                .collect();
            levels.push(up);
        }
        let top = levels[DEPTH].first().unwrap_or(&empty[DEPTH]);
        if proof::to_bytes(top) != *root {
            return Err("the node's copy of the private pool doesn't add up".into());
        }
        Ok(Self {
            notes,
            spent: spent.into_iter().collect(),
            levels,
            empty,
        })
    }
    pub fn root(&self) -> Hash {
        proof::to_bytes(self.levels[DEPTH].first().unwrap_or(&self.empty[DEPTH]))
    }
    /// Is this nullifier used?
    pub fn spent(&self, nullifier: &Hash) -> bool {
        self.spent.contains(nullifier)
    }
    pub fn holds(&self, commitment: &Hash) -> bool {
        self.notes.iter().any(|n| n.commitment == *commitment)
    }
    /// Unspent notes for these seeds: seed, position, units and nullifier.
    pub fn mine<'a>(&'a self, seeds: &'a [(Hash, Hash)]) -> Vec<Mine> {
        let by: std::collections::HashMap<&Hash, &Hash> =
            seeds.iter().map(|(seed, c)| (c, seed)).collect();
        self.notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let seed = **by.get(&n.commitment)?;
                let nullifier = proof::to_bytes(&proof::nullifier(&proof::secret(&seed), i as u32));
                (!self.spent.contains(&nullifier)).then_some(Mine {
                    seed,
                    position: i as u32,
                    units: n.units,
                    nullifier,
                })
            })
            .collect()
    }
    fn path(&self, position: u32) -> Vec<Digest> {
        (0..DEPTH)
            .map(|k| {
                *self.levels[k]
                    .get((position as usize >> k) ^ 1)
                    .unwrap_or(&self.empty[k])
            })
            .collect()
    }
    pub fn prove(&self, m: &Mine, tx: &Hash) -> R<Vec<u8>> {
        let st = Statement {
            root: proof::from_bytes(&self.root())?,
            nullifier: proof::from_bytes(&m.nullifier)?,
            value: m.units,
            tx: *tx,
        };
        proof::prove(
            &st,
            &proof::secret(&m.seed),
            m.position,
            &self.path(m.position),
        )
    }
}
/// A note this wallet can spend.
#[derive(Clone, Debug)]
pub struct Mine {
    seed: Hash,
    position: u32,
    pub units: u32,
    pub nullifier: Hash,
}
pub fn commitment(seed: &Hash) -> Hash {
    proof::to_bytes(&proof::commit(&proof::secret(seed)))
}

const PREFIX: &str = "fzp1";
/// A one-time private address: a commitment for each note of the amount asked for.
pub fn address(notes: &[Note]) -> String {
    let b = borsh::to_vec(notes).unwrap();
    let check = crate::hash(&[b"FROZEN-OPUS/PRIVATE-ADDRESS/1", &b]);
    format!("{PREFIX}{}{}", hex::encode(b), hex::encode(&check[..4]))
}
pub fn parse_address(s: &str) -> R<Vec<Note>> {
    let bad = || "that private address is damaged".to_string();
    let b = hex::decode(s.strip_prefix(PREFIX).ok_or_else(bad)?).map_err(|_| bad())?;
    let (b, sum) = b
        .split_at_checked(b.len().saturating_sub(4))
        .ok_or_else(bad)?;
    if crate::hash(&[b"FROZEN-OPUS/PRIVATE-ADDRESS/1", b])[..4] != *sum {
        return Err(bad());
    }
    let notes: Vec<Note> = borsh::from_slice(b).map_err(|_| bad())?;
    if notes.is_empty() || notes.len() > MAX_NOTES / 2 || notes.iter().any(|n| n.leaf().is_err()) {
        return Err(bad());
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_and_wallet_copy_agree() {
        let mut p = Pool::default();
        assert_eq!(
            View::new(vec![], vec![], &p.root()).unwrap().root(),
            p.root()
        );
        for i in 0..9u8 {
            let n = Note {
                commitment: commitment(&[i; 32]),
                units: VALUES[usize::from(i)],
            };
            p.apply(&[], &[n]).unwrap();
            let v = View::new(p.notes.clone(), vec![], &p.root()).unwrap();
            for m in v.mine(&[([i / 2; 32], commitment(&[i / 2; 32]))]) {
                assert_eq!(m.position, u32::from(i / 2));
                let mut at = v.levels[0][m.position as usize];
                for (k, s) in v.path(m.position).iter().enumerate() {
                    at = if m.position >> k & 1 == 0 {
                        proof::node(&at, s)
                    } else {
                        proof::node(s, &at)
                    };
                }
                assert_eq!(proof::to_bytes(&at), p.root());
            }
        }
        let mut lie = p.notes.clone();
        lie[2].units = 10_000;
        assert!(View::new(lie, vec![], &p.root()).is_err());
    }
    #[test]
    fn amounts_split_into_notes() {
        assert_eq!(split(3 * UNIT + 7), (vec![2, 1], 7));
        let (v, rest) = split(39_999 * UNIT);
        assert_eq!((atoms(v), rest), (39_999 * UNIT, 0));
        let notes = [Note {
            commitment: commitment(&[1; 32]),
            units: 20,
        }];
        let a = address(&notes);
        assert_eq!(parse_address(&a).unwrap(), notes);
        let typo = a.replacen(&a[20..21], if &a[20..21] == "0" { "1" } else { "0" }, 1);
        assert!(parse_address(&typo).is_err());
        assert!(parse_address("fzp1").is_err());
    }
}
