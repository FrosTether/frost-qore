//! Branch-local shared coinbase. Never consult wall time or a local submission queue.
use std::collections::{BTreeMap, VecDeque};
type Owner = [u8; 32];
type Weights = BTreeMap<Owner, u64>;
pub const TRACKS: usize = 12;
pub const MAX_SHARES: usize = 32;
/// Verifier (icelinker) proofs per block (OM-REHEARSAL only).
pub const MAX_VERIFIERS: usize = 32;

/// How one block's coins are divided. Every atom lands in exactly one part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    /// Mining work, over the 12-block window. Holds the fees and rounding atoms.
    pub miners: u64,
    /// Icelinker proofs, over the same window.
    pub nodes: u64,
    /// Held by the chain for AI trainers. No key can spend it yet.
    pub training: u64,
    /// Held by the chain for training validators and security audits.
    pub audit: u64,
}

impl Parts {
    /// OM anchor rules: 80% miners, 20% nodes, fees included.
    pub fn legacy(total: u64) -> Self {
        Self { miners: total - total / 5, nodes: total / 5, training: 0, audit: 0 }
    }
    /// Fair-launch rules: 65% miners, 20% nodes, 10% training, 5% audit.
    /// Only new coins are divided; fees go to miners. None on overflow.
    pub fn fair(subsidy: u64, fees: u64) -> Option<Self> {
        let (nodes, training, audit) = (subsidy / 5, subsidy / 10, subsidy / 20);
        let miners = (subsidy - nodes - training - audit).checked_add(fees)?;
        Some(Self { miners, nodes, training, audit })
    }
}

/// Work found by listeners and by verifiers over the last 12 blocks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    miners: VecDeque<Weights>,
    verifiers: VecDeque<Weights>,
}

/// Total weight per owner over a window.
fn total_weights(rows: &VecDeque<Weights>) -> Weights {
    let mut out = Weights::new();
    for row in rows {
        for (&owner, &weight) in row {
            *out.entry(owner).or_default() += weight;
        }
    }
    out
}

/// Split `pool` atoms in proportion to weight. Aggregates per owner before
/// rounding, then hands out leftover atoms by largest remainder and ascending
/// lock bytes. `weights` must not be empty.
fn split(pool: u64, mut weights: Weights) -> Weights {
    // At most 12 * 33 * (2^32 - 1) weight units. Products fit u128.
    let sum = u128::from(weights.values().sum::<u64>());
    let mut left = pool;
    let mut rank = Vec::new();
    for (&owner, value) in &mut weights {
        let product = u128::from(pool) * u128::from(*value);
        *value = (product / sum) as u64;
        left -= *value;
        rank.push((std::cmp::Reverse(product % sum), owner));
    }
    rank.sort_unstable();
    for (_, owner) in rank.into_iter().take(left as usize) {
        *weights.get_mut(&owner).unwrap() += 1;
    }
    weights
}

impl Window {
    // A block proof contributes its normal work. Additional shares have
    // their own lower difficulty. Neither share count nor luck adds chainwork.
    //
    // The node part goes to verifiers in proportion to the proofs they found over the
    // same 12-block window. Every proof costs the same work, so one lock with
    // ten proofs earns exactly what ten locks with one proof each earn. A miner
    // who leaves verifiers out of a block does not gain that part: it still goes
    // to the window's verifiers. Only a window with none pays it to the winner.
    pub fn advance(
        &mut self,
        winner: Owner,
        work: u64,
        shares: &[Owner],
        verifiers: &[Owner],
        total: u64,
    ) -> Result<Weights, &'static str> {
        self.advance_with(winner, work, share_work(work), shares, verifiers, Parts::legacy(total))
    }

    /// `proof_work` is the weight of one share or verifier proof. It differs
    /// from share_work(work) when the proofs were found at another height.
    /// Pays the miner and node parts; the caller holds the other two.
    pub fn advance_with(
        &mut self,
        winner: Owner,
        work: u64,
        proof_work: u64,
        shares: &[Owner],
        verifiers: &[Owner],
        parts: Parts,
    ) -> Result<Weights, &'static str> {
        if work == 0
            || work > u32::MAX as u64
            || proof_work == 0
            || proof_work > u32::MAX as u64
            || shares.len() > MAX_SHARES
            || verifiers.len() > MAX_VERIFIERS
            || winner == [0; 32]
            || shares.contains(&[0; 32])
            || verifiers.contains(&[0; 32])
        {
            return Err("invalid reward inputs");
        }
        let mut row = BTreeMap::from([(winner, work)]);
        for &owner in shares {
            *row.entry(owner).or_default() += proof_work;
        }
        let mut seen = Weights::new();
        for &owner in verifiers {
            *seen.entry(owner).or_default() += proof_work;
        }
        for (rows, row) in [(&mut self.miners, row), (&mut self.verifiers, seen)] {
            if rows.len() == TRACKS {
                rows.pop_front();
            }
            rows.push_back(row);
        }
        let bonus = parts.nodes;
        let mut paid = split(parts.miners, total_weights(&self.miners));
        let checked = total_weights(&self.verifiers);
        if checked.is_empty() {
            *paid.entry(winner).or_default() += bonus;
        } else {
            for (owner, value) in split(bonus, checked) {
                *paid.entry(owner).or_default() += value;
            }
        }
        paid.retain(|_, v| *v != 0);
        Ok(paid)
    }
}

pub fn share_work(work: u64) -> u64 {
    (work / 4).max(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Owner = [1; 32];
    const B: Owner = [2; 32];
    const C: Owner = [3; 32];
    const D: Owner = [4; 32];
    #[test]
    fn example_and_aggregation() {
        let got = Window::default()
            .advance(A, 8, &[B, B, B, C, C, D], &[], 1_337_013_370)
            .unwrap();
        assert_eq!(
            got,
            BTreeMap::from([
                (A, 695246952),
                (B, 320883209),
                (C, 213922139),
                (D, 106961070)
            ])
        );
        assert_eq!(
            Window::default().advance(A, 8, &[A, A], &[], 10).unwrap(),
            BTreeMap::from([(A, 10)])
        );
    }
    #[test]
    fn verifiers_split_the_bonus_by_work() {
        // 80% pool as before; the 20% (267,402,674) is split by proofs: C one, D two.
        let total = 1_337_013_370;
        let got = Window::default().advance(A, 8, &[B, B, B, C, C, D], &[C, D, D], total).unwrap();
        assert_eq!(got.values().sum::<u64>(), total);
        assert_eq!(got[&B], 320883209);
        assert_eq!(got[&A], 695246952 - total / 5);
        assert_eq!(got[&C], 213922139 + 89134225);
        assert_eq!(got[&D], 106961070 + 178268449);
        assert!(Window::default().advance(A, 8, &[], &[[0; 32]], 10).is_err());
        assert!(Window::default().advance(A, 8, &[], &[B; 33], 10).is_err());
    }
    #[test]
    fn fair_parts_keep_every_atom() {
        let p = Parts::fair(1_337_013_370, 7).unwrap();
        assert_eq!(
            p,
            Parts { miners: 869_058_691 + 7, nodes: 267_402_674, training: 133_701_337, audit: 66_850_668 }
        );
        for n in [0, 1, 4, 5, 9, 19, 20, 21, 11_098_978_495, u64::MAX] {
            let p = Parts::fair(n, 0).unwrap();
            assert_eq!(p.miners + p.nodes + p.training + p.audit, n);
        }
        assert_eq!(Parts::fair(100, u64::MAX), None);
        let got = Window::default().advance_with(A, 8, 2, &[B], &[C], p).unwrap();
        assert_eq!(got[&C], p.nodes);
        assert_eq!(got.values().sum::<u64>(), p.miners + p.nodes);
    }
    #[test]
    fn extra_identities_earn_nothing_extra() {
        // One honest verifier with 8 proofs against someone with 8 proofs under 8 names.
        let names: Vec<Owner> = (10..18).map(|i| [i; 32]).collect();
        let mut proofs = vec![B; 8];
        proofs.extend(&names);
        let got = Window::default().advance(A, 8, &[], &proofs, 1_600_000).unwrap();
        assert_eq!(got[&B], 160_000);
        assert_eq!(names.iter().map(|n| got[n]).sum::<u64>(), 160_000);
    }
    #[test]
    fn leaving_verifiers_out_does_not_pay_the_miner() {
        let mut w = Window::default();
        w.advance(A, 8, &[], &[B], 1_000).unwrap();
        for _ in 1..TRACKS {
            let got = w.advance(A, 8, &[], &[], 1_000).unwrap();
            assert_eq!((got[&A], got[&B]), (800, 200));
        }
        // With no proof in 12 blocks there is no verifier left to pay.
        assert_eq!(w.advance(A, 8, &[], &[], 1_000).unwrap(), BTreeMap::from([(A, 1_000)]));
    }
    #[test]
    fn branch_expiry_and_difficulty() {
        let mut w = Window::default();
        w.advance(A, 16, &[], &[], 100).unwrap();
        let fork = w.clone();
        assert_eq!(w.advance(B, 4, &[], &[], 100).unwrap()[&A], 64);
        for _ in 2..12 {
            assert!(w.advance(B, 4, &[], &[], 100).unwrap().contains_key(&A));
        }
        assert_eq!(w.advance(B, 4, &[], &[], 100).unwrap()[&B], 100);
        assert_eq!(fork.clone().advance(A, 4, &[], &[], 100).unwrap()[&A], 100);
    }
    #[test]
    fn atom_ties_and_bounds() {
        let mut w = Window::default();
        assert_eq!(
            w.advance(C, 2, &[B, A], &[], 1).unwrap(),
            BTreeMap::from([(A, 1)])
        );
        let before = w.clone();
        assert!(w.advance(A, 1, &[B; 33], &[], 1).is_err());
        assert!(w.advance(A, 1, &[[0; 32]], &[], 1).is_err());
        assert_eq!(w, before);
        for i in 0..128u64 {
            let total = [0, 1, 4, 5, 51, 1_337_013_370, 11_098_978_495, u64::MAX][i as usize % 8];
            let pay = w
                .advance([i as u8 + 1; 32], u32::MAX as u64, &[B; 32], &[C; 32], total)
                .unwrap();
            assert_eq!(
                pay.values().map(|v| u128::from(*v)).sum::<u128>(),
                u128::from(total)
            );
            assert!(pay.values().all(|v| *v > 0));
        }
    }
}
