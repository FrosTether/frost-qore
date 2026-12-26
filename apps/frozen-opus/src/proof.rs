//! The zero-knowledge proof behind a private spend.
//!
//! A note is `leaf = H(H(secret), value)` in a Merkle tree. To spend it, the
//! owner publishes `nullifier = H(secret, position)` and proves, without
//! saying which note it is, that a note of this value with this nullifier is
//! under this root. The proof is a STARK: it rests on hash functions only, so
//! no known quantum algorithm breaks it the way Shor's breaks curves.
//!
//! The circuit is ours and unreviewed. Plonky3 supplies the proof system.
//!
//! The trace has one Poseidon2 permutation per row: nullifier, commitment,
//! leaf, then the path to the root. The rest is padding, which the hiding
//! commitment needs.
use crate::{random, Hash, R};
use p3_air::{Air, AirBuilder, BaseAir, WindowAccess};
use p3_challenger::{HashChallenger, SerializingChallenger32};
use p3_commit::ExtensionMmcs;
use p3_dft::Radix2DitParallel;
use p3_field::extension::QuinticTrinomialExtensionField;
use p3_field::{PrimeCharacteristicRing, PrimeField32, PrimeField64};
use p3_fri::{FriParameters, HidingFriPcs};
use p3_keccak::{Keccak256Hash, KeccakF};
use p3_koala_bear::{
    GenericPoseidon2LinearLayersKoalaBear as Layers, KoalaBear,
    KOALABEAR_POSEIDON2_RC_16_EXTERNAL_FINAL as RC_LAST,
    KOALABEAR_POSEIDON2_RC_16_EXTERNAL_INITIAL as RC_FIRST,
    KOALABEAR_POSEIDON2_RC_16_INTERNAL as RC_MID,
};
use p3_matrix::dense::RowMajorMatrix;
use p3_merkle_tree::MerkleTreeHidingMmcs;
use p3_poseidon2::GenericPoseidon2LinearLayers;
use p3_symmetric::{CompressionFunctionFromHasher, PaddingFreeSponge, SerializingHasher};
use p3_uni_stark::{Proof, StarkConfig};
use rand::{rngs::StdRng, SeedableRng};
use std::borrow::Cow;

pub type F = KoalaBear;
pub type Digest = [F; 8];
pub const DEPTH: usize = 24;
const ROWS: usize = 128;
const FIRST_NODE: usize = 3;
const LAST_NODE: usize = FIRST_NODE + DEPTH - 1;
const TAG_NULLIFIER: u32 = 1;
const TAG_COMMIT: u32 = 2;
const TAG_LEAF: u32 = 3;

// Columns: the permutation's input, the state after each full round, the
// S-box output of each partial round, then the path bit and the position left.
const HALF: usize = 4;
const MID: usize = 20;
const A: usize = 16;
const B: usize = A + HALF * 16;
const C: usize = B + MID;
const BIT: usize = C + HALF * 16;
const POS: usize = BIT + 1;
const WIDTH: usize = POS + 1;

fn cube<T: PrimeCharacteristicRing>(x: T) -> T {
    x.cube()
}
fn full<T: PrimeCharacteristicRing + From<F>>(s: &mut [T; 16], rc: &[F; 16]) {
    for (x, c) in s.iter_mut().zip(rc) {
        *x = cube(x.clone() + T::from(*c));
    }
    <Layers as GenericPoseidon2LinearLayers<16>>::external_linear_layer(s);
}
/// Poseidon2, writing each committed value through `put(column, value)`.
fn permute(input: [F; 16], mut put: impl FnMut(usize, F)) -> [F; 16] {
    let mut s = input;
    for (i, x) in s.iter().enumerate() {
        put(i, *x);
    }
    <Layers as GenericPoseidon2LinearLayers<16>>::external_linear_layer(&mut s);
    for (r, rc) in RC_FIRST.iter().enumerate() {
        full(&mut s, rc);
        s.iter()
            .enumerate()
            .for_each(|(i, x)| put(A + r * 16 + i, *x));
    }
    for (r, rc) in RC_MID.iter().enumerate() {
        s[0] = cube(s[0] + *rc);
        put(B + r, s[0]);
        <Layers as GenericPoseidon2LinearLayers<16>>::internal_linear_layer(&mut s);
    }
    for (r, rc) in RC_LAST.iter().enumerate() {
        full(&mut s, rc);
        s.iter()
            .enumerate()
            .for_each(|(i, x)| put(C + r * 16 + i, *x));
    }
    s
}
/// One-way compression: the permutation plus its input, cut to half.
/// Without the added input it could be run backwards.
fn compress(input: [F; 16]) -> Digest {
    let out = permute(input, |_, _| ());
    std::array::from_fn(|i| out[i] + input[i])
}
fn block(left: &Digest, at8: u32, tag: u32) -> [F; 16] {
    let mut s = [F::ZERO; 16];
    s[..8].copy_from_slice(left);
    s[8] = F::from_u32(at8);
    s[9] = F::from_u32(tag);
    s
}
/// A digest as bytes: eight little-endian numbers.
pub fn to_bytes(d: &Digest) -> Hash {
    let mut b = [0; 32];
    for (c, x) in b.chunks_mut(4).zip(d) {
        c.copy_from_slice(&x.as_canonical_u32().to_le_bytes());
    }
    b
}
/// Each digest has exactly one spelling. Accepting `x + p` for `x` would give
/// one note two nullifiers.
pub fn from_bytes(b: &Hash) -> R<Digest> {
    let mut d = [F::ZERO; 8];
    for (x, c) in d.iter_mut().zip(b.chunks(4)) {
        let n = u32::from_le_bytes(c.try_into().unwrap());
        if n >= F::ORDER_U32 {
            return Err("a private-pool value is out of range".into());
        }
        *x = F::from_u32(n);
    }
    Ok(d)
}
/// A note's secret from a 32-byte seed, close to uniform.
pub fn secret(seed: &Hash) -> Digest {
    let part = |n: u8| crate::hash(&[b"FROZEN-OPUS/NOTE-SECRET/1", &[n], seed]);
    let wide = [part(0), part(1)].concat();
    std::array::from_fn(|i| {
        F::from_u64(u64::from_le_bytes(wide[i * 8..i * 8 + 8].try_into().unwrap()) % F::ORDER_U64)
    })
}

pub fn commit(secret: &Digest) -> Digest {
    compress(block(secret, 0, TAG_COMMIT))
}
pub fn nullifier(secret: &Digest, position: u32) -> Digest {
    compress(block(secret, position, TAG_NULLIFIER))
}
pub fn leaf(commitment: &Digest, value: u32) -> Digest {
    compress(block(commitment, value, TAG_LEAF))
}
pub fn node(l: &Digest, r: &Digest) -> Digest {
    let mut s = [F::ZERO; 16];
    s[..8].copy_from_slice(l);
    s[8..].copy_from_slice(r);
    compress(s)
}

/// What everyone can see: root, nullifier, value code and the transaction.
#[derive(Clone, Debug)]
pub struct Statement {
    pub root: Digest,
    pub nullifier: Digest,
    pub value: u32,
    pub tx: Hash,
}
impl Statement {
    fn public(&self) -> Vec<F> {
        let mut v = [self.root, self.nullifier].concat();
        v.push(F::from_u32(self.value));
        // The circuit doesn't constrain these. They enter the transcript, so
        // a proof made for one transaction doesn't check out for another.
        v.extend(
            self.tx
                .chunks(3)
                .map(|c| F::from_u32(c.iter().fold(0, |n, b| n << 8 | u32::from(*b)))),
        );
        v
    }
}
const PUBLIC: usize = 8 + 8 + 1 + 11;

pub struct Spend {
    selectors: Vec<Vec<F>>,
}
impl Default for Spend {
    fn default() -> Self {
        let on = |f: &dyn Fn(usize) -> bool| (0..ROWS).map(|r| F::from_bool(f(r))).collect();
        Self {
            selectors: vec![
                on(&|r| r == 0),
                on(&|r| r == 1),
                on(&|r| r == 2),
                on(&|r| (FIRST_NODE..=LAST_NODE).contains(&r)),
                on(&|r| r == LAST_NODE),
            ],
        }
    }
}
impl BaseAir<F> for Spend {
    fn width(&self) -> usize {
        WIDTH
    }
    fn num_public_values(&self) -> usize {
        PUBLIC
    }
    fn num_periodic_columns(&self) -> usize {
        self.selectors.len()
    }
    fn periodic_columns(&self) -> Cow<'_, [Vec<F>]> {
        Cow::Borrowed(&self.selectors)
    }
}
impl<AB: AirBuilder<F = F>> Air<AB> for Spend {
    fn eval(&self, b: &mut AB) {
        let main = b.main();
        let me: Vec<AB::Expr> = main.current_slice().iter().map(|x| (*x).into()).collect();
        let next: Vec<AB::Expr> = main.next_slice().iter().map(|x| (*x).into()).collect();
        let sel: Vec<AB::Expr> = b.periodic_values().iter().map(|x| (*x).into()).collect();
        let public: Vec<AB::Expr> = b.public_values().iter().map(|x| (*x).into()).collect();
        let [nul, com, leaf, node, last] = <[AB::Expr; 5]>::try_from(sel).ok().unwrap();

        // Every row is one Poseidon2 permutation.
        let mut s: [AB::Expr; 16] = std::array::from_fn(|i| me[i].clone());
        <Layers as GenericPoseidon2LinearLayers<16>>::external_linear_layer(&mut s);
        for (r, rc) in RC_FIRST.iter().enumerate() {
            full(&mut s, rc);
            for (i, x) in s.iter_mut().enumerate() {
                let kept = me[A + r * 16 + i].clone();
                b.assert_eq(std::mem::replace(x, kept.clone()), kept);
            }
        }
        for (r, rc) in RC_MID.iter().enumerate() {
            let kept = me[B + r].clone();
            b.assert_eq(cube(s[0].clone() + AB::Expr::from(*rc)), kept.clone());
            s[0] = kept;
            <Layers as GenericPoseidon2LinearLayers<16>>::internal_linear_layer(&mut s);
        }
        for (r, rc) in RC_LAST.iter().enumerate() {
            full(&mut s, rc);
            for (i, x) in s.iter_mut().enumerate() {
                let kept = me[C + r * 16 + i].clone();
                b.assert_eq(std::mem::replace(x, kept.clone()), kept);
            }
        }
        let digest: [AB::Expr; 8] = std::array::from_fn(|i| s[i].clone() + me[i].clone());

        // Fixed inputs of the first three rows.
        let tag = nul.clone() * F::from_u32(TAG_NULLIFIER)
            + com.clone() * F::from_u32(TAG_COMMIT)
            + leaf.clone() * F::from_u32(TAG_LEAF);
        let head = nul.clone() + com.clone() + leaf.clone();
        b.assert_zero(head.clone() * me[9].clone() - tag);
        for x in &me[10..16] {
            b.assert_zero(head.clone() * x.clone());
        }
        b.assert_zero(nul.clone() * (me[8].clone() - me[POS].clone()));
        b.assert_zero(com.clone() * me[8].clone());
        b.assert_zero(leaf.clone() * (me[8].clone() - public[16].clone()));

        // The same secret makes the nullifier and the commitment.
        let climbs = leaf + node.clone() - last.clone();
        let bit = next[BIT].clone();
        for i in 0..8 {
            b.assert_zero(nul.clone() * (next[i].clone() - me[i].clone()));
            b.assert_zero(nul.clone() * (digest[i].clone() - public[8 + i].clone()));
            b.assert_zero(com.clone() * (next[i].clone() - digest[i].clone()));
            // Each digest is the left or right child of the node above it.
            let child = next[i].clone() + bit.clone() * (next[8 + i].clone() - next[i].clone());
            b.assert_zero(climbs.clone() * (child - digest[i].clone()));
            b.assert_zero(last.clone() * (digest[i].clone() - public[i].clone()));
        }

        // The path bits spell the position that the nullifier used.
        b.assert_zero(node.clone() * me[BIT].clone() * (me[BIT].clone() - AB::Expr::ONE));
        b.assert_zero(head * (next[POS].clone() - me[POS].clone()));
        let rest = me[POS].clone() - me[BIT].clone();
        b.assert_zero((node - last.clone()) * (rest.clone() - next[POS].clone().double()));
        b.assert_zero(last * rest);
    }
}

fn trace(secret: &Digest, value: u32, position: u32, path: &[Digest]) -> RowMajorMatrix<F> {
    let mut inputs = vec![
        block(secret, position, TAG_NULLIFIER),
        block(secret, 0, TAG_COMMIT),
        block(&commit(secret), value, TAG_LEAF),
    ];
    let mut at = compress(inputs[2]);
    for (k, side) in path.iter().enumerate() {
        let (l, r) = if position >> k & 1 == 0 {
            (&at, side)
        } else {
            (side, &at)
        };
        let mut s = [F::ZERO; 16];
        s[..8].copy_from_slice(l);
        s[8..].copy_from_slice(r);
        at = compress(s);
        inputs.push(s);
    }
    inputs.resize(ROWS, [F::ZERO; 16]);
    let mut cells = F::zero_vec(ROWS * WIDTH);
    for (r, (row, input)) in cells.chunks_mut(WIDTH).zip(inputs).enumerate() {
        let _ = permute(input, |c, x| row[c] = x);
        let k = r.saturating_sub(FIRST_NODE);
        if r <= LAST_NODE {
            row[POS] = F::from_u32(position >> k);
        }
        if (FIRST_NODE..=LAST_NODE).contains(&r) {
            row[BIT] = F::from_u32(position >> k & 1);
        }
    }
    RowMajorMatrix::new(cells, WIDTH)
}

// Merkle trees and the transcript use Keccak, not Poseidon2.
type Challenge = QuinticTrinomialExtensionField<F>;
type Sponge = PaddingFreeSponge<KeccakF, 25, 17, 4>;
const SALT: usize = 8;
type Mmcs = MerkleTreeHidingMmcs<
    [F; p3_keccak::VECTOR_LEN],
    [u64; p3_keccak::VECTOR_LEN],
    SerializingHasher<Sponge>,
    CompressionFunctionFromHasher<Sponge, 2, 4>,
    StdRng,
    2,
    4,
    SALT,
>;
type ChallengeMmcs = ExtensionMmcs<F, Challenge, Mmcs>;
type Pcs = HidingFriPcs<F, Radix2DitParallel<F>, Mmcs, ChallengeMmcs, StdRng>;
type Challenger = SerializingChallenger32<F, HashChallenger<u8, Keccak256Hash, 32>>;
type Config = StarkConfig<Pcs, Challenge, Challenger>;
const BLINDS: usize = 5;
/// Largest proof a node accepts. Real ones are near 137 KB.
pub const MAX_PROOF: usize = 150_000;

/// `security_level` checks what these settings give.
fn fri<M>(mmcs: M) -> FriParameters<M> {
    FriParameters {
        log_blowup: 5,
        log_final_poly_len: 2,
        max_log_arity: 2,
        num_queries: 46,
        batch_proof_of_work_bits: 16,
        commit_proof_of_work_bits: 16,
        query_proof_of_work_bits: 16,
        mmcs,
    }
}
/// The seed makes the prover's blinding. A verifier doesn't use it.
fn config(seed: Hash) -> Config {
    let mut rng = StdRng::from_seed(seed);
    let sponge = Sponge::new(KeccakF {});
    let mmcs = Mmcs::new(
        SerializingHasher::new(sponge),
        CompressionFunctionFromHasher::new(sponge),
        0,
        StdRng::from_rng(&mut rng),
    );
    let fri = fri(ChallengeMmcs::new(mmcs.clone()));
    let pcs = Pcs::new(
        Radix2DitParallel::default(),
        mmcs,
        fri,
        BLINDS,
        StdRng::from_rng(&mut rng),
    );
    let start = [&b"FROZEN-OPUS/POOL/1"[..], &crate::ledger::network()].concat();
    Config::new(pcs, Challenger::from_hasher(start, Keccak256Hash))
}

/// Prove a spend. `path` is the note's siblings, from the leaf up.
pub fn prove(st: &Statement, secret: &Digest, position: u32, path: &[Digest]) -> R<Vec<u8>> {
    // Proving a false statement would give a proof nobody accepts, so stop here.
    let mut at = leaf(&commit(secret), st.value);
    for (k, side) in path.iter().enumerate() {
        at = if position >> k & 1 == 0 {
            node(&at, side)
        } else {
            node(side, &at)
        };
    }
    if path.len() != DEPTH || at != st.root || nullifier(secret, position) != st.nullifier {
        return Err("this note isn't under that root".into());
    }
    let proof = p3_uni_stark::prove(
        &config(random()),
        &Spend::default(),
        trace(secret, st.value, position, path),
        &st.public(),
    )
    .map_err(|e| format!("could not make the private proof: {e:?}"))?;
    let bytes = postcard::to_allocvec(&proof).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_PROOF {
        return Err("the private proof came out too large, try again".into());
    }
    Ok(bytes)
}
pub fn verify(st: &Statement, proof: &[u8]) -> R<()> {
    const BAD: &str = "a private spend's proof doesn't hold";
    if proof.len() > MAX_PROOF {
        return Err("a private spend's proof is too large".into());
    }
    // A stranger's bytes must never take the node down, even through a library bug.
    let ok = std::panic::catch_unwind(|| {
        let (p, rest) = postcard::take_from_bytes::<Proof<Config>>(proof).ok()?;
        // The selector columns only mean what they should at this exact length.
        // Hiding doubles it.
        (rest.is_empty() && p.degree_bits == ROWS.ilog2() as usize + 1).then_some(())?;
        p3_uni_stark::verify(&config([0; 32]), &Spend::default(), &p, &st.public()).ok()
    });
    ok.ok().flatten().ok_or_else(|| BAD.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use p3_field::coset::TwoAdicMultiplicativeCoset;
    use p3_symmetric::Permutation;
    use p3_uni_stark::{AirLayout, OpeningShape, ProvenSecurity, StarkSecurityParams};

    fn example(position: u32) -> (Statement, Digest, Vec<Digest>) {
        let s = secret(&[7; 32]);
        let path: Vec<Digest> = (0..DEPTH)
            .map(|k| std::array::from_fn(|i| F::from_usize(k * 8 + i)))
            .collect();
        let mut at = leaf(&commit(&s), 10);
        for (k, side) in path.iter().enumerate() {
            at = if position >> k & 1 == 0 {
                node(&at, side)
            } else {
                node(side, &at)
            };
        }
        let st = Statement {
            root: at,
            nullifier: nullifier(&s, position),
            value: 10,
            tx: [9; 32],
        };
        (st, s, path)
    }
    /// Does a filled-in trace satisfy every rule of the circuit?
    fn holds(t: &RowMajorMatrix<F>, st: &Statement) -> bool {
        std::panic::catch_unwind(|| {
            p3_air::check_constraints(&Spend::default(), t, &st.public());
        })
        .is_ok()
    }
    #[test]
    fn hash_is_standard_poseidon2_with_feed_forward() {
        let x: [F; 16] = std::array::from_fn(|i| F::from_usize(i * 7 + 1));
        let y = p3_koala_bear::default_koalabear_poseidon2_16().permute(x);
        assert_eq!(compress(x), std::array::from_fn(|i| x[i] + y[i]));
    }
    #[test]
    fn a_proof_holds_only_for_its_statement() {
        let (st, s, path) = example(0b1010_0110);
        let p = prove(&st, &s, 0b1010_0110, &path).unwrap();
        println!("proof: {} bytes", p.len());
        verify(&st, &p).unwrap();
        let mut others = vec![st.clone(); 5];
        others[0].root[3] += F::ONE;
        others[1].nullifier[0] += F::ONE;
        others[2].value = 20;
        others[3].tx[0] ^= 0x80;
        others[4].tx[31] ^= 1;
        for bad in others {
            assert!(verify(&bad, &p).is_err());
        }
        assert_ne!(p, prove(&st, &s, 0b1010_0110, &path).unwrap(), "blinded");
        // Damaged proofs are refused and don't panic.
        for i in (0..p.len()).step_by(p.len() / 60) {
            let mut b = p.clone();
            b[i] ^= 1 << (i % 8);
            assert!(verify(&st, &b).is_err(), "byte {i}");
        }
        assert!(verify(&st, &p[..p.len() - 1]).is_err());
        assert!(verify(&st, &[&p[..], &[0]].concat()).is_err());
        assert!(verify(&st, &[]).is_err());
    }
    #[test]
    fn other_trace_lengths_are_refused() {
        let (st, s, path) = example(3);
        let t = trace(&s, 10, 3, &path);
        let twice = RowMajorMatrix::new([&t.values[..], &t.values].concat(), WIDTH);
        for (t, fine) in [(t, true), (twice, false)] {
            let c = config([1; 32]);
            let p = p3_uni_stark::prove(&c, &Spend::default(), t, &st.public()).unwrap();
            assert!(p3_uni_stark::verify(&c, &Spend::default(), &p, &st.public()).is_ok());
            let bytes = postcard::to_allocvec(&p).unwrap();
            assert_eq!(verify(&st, &bytes).is_ok(), fine);
        }
    }
    #[test]
    fn the_circuit_refuses_every_shortcut() {
        let (st, s, path) = example(5);
        let good = trace(&s, 10, 5, &path);
        assert!(holds(&good, &st));
        let refused = |t: &RowMajorMatrix<F>, st: &Statement, why: &str| {
            assert!(!holds(t, st), "{why}");
        };
        // Claims that differ from the note.
        for (i, why) in ["root", "nullifier"].iter().enumerate() {
            let mut b = st.clone();
            [&mut b.root, &mut b.nullifier][i][7] += F::ONE;
            refused(&good, &b, why);
        }
        let mut b = st.clone();
        b.value = 1000;
        refused(&good, &b, "a bigger value");
        let mut b = st.clone();
        b.value = 1000;
        refused(&trace(&s, 1000, 5, &path), &b, "a bigger value, own trace");
        // A second nullifier for the same note, through another position.
        for fake in [4, 5 + (1 << DEPTH), 6] {
            let mut b = st.clone();
            b.nullifier = nullifier(&s, fake);
            refused(&trace(&s, 10, fake, &path), &b, "another position");
            let mut t = good.clone();
            let row = permuted(block(&s, fake, TAG_NULLIFIER));
            t.values[..POS].copy_from_slice(&row[..POS]);
            refused(&t, &b, "position swapped in the nullifier only");
            for r in 0..=FIRST_NODE {
                t.values[r * WIDTH + POS] = F::from_u32(fake);
            }
            refused(&t, &b, "position swapped before the path");
        }
        // Somebody else's nullifier secret, or other tags.
        let other = secret(&[8; 32]);
        for input in [block(&other, 5, TAG_NULLIFIER), block(&s, 5, TAG_COMMIT), {
            let mut x = block(&s, 5, TAG_NULLIFIER);
            x[15] = F::ONE;
            x
        }] {
            let mut t = good.clone();
            t.values[..POS].copy_from_slice(&permuted(input)[..POS]);
            let mut b = st.clone();
            b.nullifier = compress(input);
            refused(&t, &b, "a made-up nullifier");
        }
        // Changing any single cell that matters breaks a rule.
        for r in [0, 1, 2, FIRST_NODE, LAST_NODE - 1, LAST_NODE] {
            for c in 0..WIDTH {
                if c == BIT && r < FIRST_NODE {
                    continue; // not used in these rows
                }
                let mut t = good.clone();
                t.values[r * WIDTH + c] += F::ONE;
                refused(&t, &st, &format!("row {r} column {c}"));
            }
        }
    }
    fn permuted(input: [F; 16]) -> Vec<F> {
        let mut row = F::zero_vec(WIDTH);
        let _ = permute(input, |c, x| row[c] = x);
        row
    }
    #[test]
    fn one_spelling_per_digest() {
        let d = secret(&[1; 32]);
        assert_eq!(from_bytes(&to_bytes(&d)).unwrap(), d);
        let mut b = [0; 32];
        assert!(from_bytes(&b).is_ok());
        b[4..8].copy_from_slice(&F::ORDER_U32.to_le_bytes());
        assert!(from_bytes(&b).is_err());
    }
    /// Plonky3's own calculator, with the proven (not conjectured) bounds.
    #[test]
    fn security_level() {
        let f = fri(());
        let air = Spend::default();
        let p = StarkSecurityParams::from_air::<F, Challenge, _>(
            f.security_regime(),
            &air,
            AirLayout::from_air::<F>(&air),
            TwoAdicMultiplicativeCoset::new(F::ONE, ROWS.ilog2() as usize).unwrap(),
            154,
            128,
            2,
            OpeningShape::hiding(BLINDS),
            f.grinding_sites(),
        );
        let bits = ProvenSecurity::compute_from_proof(ROWS.ilog2() as usize, &p);
        assert!(bits.security_bits() >= 128, "{bits:?}");
    }
}
