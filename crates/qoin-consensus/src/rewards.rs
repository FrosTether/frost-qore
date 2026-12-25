//! Branch-local shared coinbase. Never consult wall time or a local submission queue.
use std::collections::{BTreeMap, VecDeque};
type Owner = [u8; 32];
type Weights = BTreeMap<Owner, u64>;
pub const TRACKS: usize = 12;
pub const MAX_SHARES: usize = 32;
/// Verifier attestations per block (OM-REHEARSAL only).
pub const MAX_VERIFIERS: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window(VecDeque<Weights>);

impl Window {
    // A block proof contributes its normal work. Additional shares have
    // their own lower difficulty. Neither share count nor luck adds chainwork.
    // The 20% bonus goes to the block's verifiers in equal parts when it has
    // any (they rebuilt the parent block's sine), otherwise to the winner.
    pub fn advance(
        &mut self,
        winner: Owner,
        work: u64,
        shares: &[Owner],
        verifiers: &[Owner],
        total: u64,
    ) -> Result<Weights, &'static str> {
        if work == 0
            || work > u32::MAX as u64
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
            *row.entry(owner).or_default() += share_work(work);
        }
        if self.0.len() == TRACKS {
            self.0.pop_front();
        }
        self.0.push_back(row);
        let mut weights = Weights::new();
        for track in &self.0 {
            for (&owner, &weight) in track {
                *weights.entry(owner).or_default() += weight;
            }
        }
        // At most 12 * 33 * (2^32 - 1) weight units. Products fit u128.
        let sum = u128::from(weights.values().sum::<u64>());
        let bonus = total / 5;
        let pool = total - bonus;
        let mut left = pool;
        let mut rank = Vec::new();
        for (&owner, value) in &mut weights {
            let product = u128::from(pool) * u128::from(*value);
            *value = (product / sum) as u64;
            left -= *value;
            rank.push((std::cmp::Reverse(product % sum), owner));
        }
        // Largest remainder, then ascending lock bytes. Aggregate before rounding.
        rank.sort_unstable();
        for (_, owner) in rank.into_iter().take(left as usize) {
            *weights.get_mut(&owner).unwrap() += 1;
        }
        let mut paid: Vec<Owner> = verifiers.to_vec();
        paid.sort_unstable();
        paid.dedup();
        if paid.is_empty() {
            *weights.entry(winner).or_default() += bonus;
        } else {
            // Equal parts; the remainder goes one atom each in ascending lock order.
            let each = bonus / paid.len() as u64;
            let extra = (bonus % paid.len() as u64) as usize;
            for (i, owner) in paid.iter().enumerate() {
                *weights.entry(*owner).or_default() += each + u64::from(i < extra);
            }
        }
        weights.retain(|_, v| *v != 0);
        Ok(weights)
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
    fn verifiers_take_the_bonus() {
        // 80% pool as before; the 20% (267,402,674) goes to the verifiers, not the winner.
        let got = Window::default().advance(A, 8, &[B, B, B, C, C, D], &[C, D, D], 1_337_013_370).unwrap();
        assert_eq!(got.values().sum::<u64>(), 1_337_013_370);
        assert_eq!(got[&B], 320883209);
        assert_eq!(got[&A], 695246952 - 1_337_013_370 / 5);
        assert_eq!(got[&C], 213922139 + 133701337);
        assert_eq!(got[&D], 106961070 + 133701337);
        assert!(Window::default().advance(A, 8, &[], &[[0; 32]], 10).is_err());
        assert!(Window::default().advance(A, 8, &[], &[B; 17], 10).is_err());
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
                .advance([i as u8 + 1; 32], u32::MAX as u64, &[B; 32], &[], total)
                .unwrap();
            assert_eq!(
                pay.values().map(|v| u128::from(*v)).sum::<u128>(),
                u128::from(total)
            );
            assert!(pay.values().all(|v| *v > 0));
        }
    }
}
