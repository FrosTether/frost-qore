//! Coins per block: the curve of mQoin, the Wownero-like coin in `frost-wownero`.
//!
//! reward(n) = 31.337031492 * e^(-n / 859,973), cut to 8 decimals, with a tail
//! of 0.61803398. It falls a little every block and halves about every 596,088
//! blocks (5 years 8 months at 300 s). The tail runs until the supply cap. No
//! premine. The integer steps below are the rule; no floating point is used.
//!
//! OPUS-REHEARSAL only. qoin-primitives dropped this curve when every QOIN
//! network moved to the mainnet schedule.
use qoin_primitives::monetary::MAX_SUPPLY_ATOMS;

/// 31.337031492 in billionths, one digit finer than an atom.
pub const START_NANO: u64 = 31_337_031_492;
pub const TAIL_ATOMS: u64 = 61_803_398;
pub const TAIL_HEIGHT: u64 = 3_376_265;
/// floor(2^64 * e^(-2^k / 859,973)) for k = 0..=21.
const DECAY: [u64; 22] = [
    18_446_722_623_346_169_828,
    18_446_701_173_007_731_092,
    18_446_658_272_405_682_660,
    18_446_572_471_500_901_137,
    18_446_400_870_888_592_968,
    18_446_057_674_452_944_152,
    18_445_371_300_737_100_825,
    18_443_998_629_923_905_152,
    18_441_253_594_744_869_699,
    18_435_764_749_963_387_872,
    18_424_791_961_004_579_632,
    18_402_865_971_893_575_573,
    18_359_092_240_139_399_059,
    18_271_856_894_373_138_105,
    18_098_627_759_696_206_676,
    17_757_080_895_966_229_172,
    17_093_201_959_432_871_626,
    15_838_976_897_954_233_914,
    13_599_862_836_036_979_468,
    10_026_499_441_851_148_156,
    5_449_779_682_297_351_160,
    1_610_045_570_476_029_843,
];

/// The curve alone, before the supply cap.
pub const fn curve_atoms(height: u64) -> u64 {
    if height >= TAIL_HEIGHT {
        return TAIL_ATOMS;
    }
    let mut factor = 1u128 << 64;
    let mut k = 0;
    while k < DECAY.len() {
        if height >> k & 1 == 1 {
            factor = if factor == 1 << 64 {
                DECAY[k] as u128
            } else {
                factor * DECAY[k] as u128 >> 64
            };
        }
        k += 1;
    }
    ((START_NANO as u128 * factor >> 64) / 10) as u64
}

/// Block reward given what the branch has already issued.
pub const fn subsidy_atoms(height: u64, issued: u64) -> u64 {
    let left = MAX_SUPPLY_ATOMS.saturating_sub(issued);
    let reward = curve_atoms(height);
    if reward < left {
        reward
    } else {
        left
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_curve() {
        assert_eq!(curve_atoms(0), 3_133_703_149);
        assert_eq!(curve_atoms(1), 3_133_699_505);
        assert_eq!(curve_atoms(596_088), 1_566_851_320);
        assert_eq!(curve_atoms(1_192_176), 783_425_532);
        assert_eq!(curve_atoms(u64::MAX), TAIL_ATOMS);
        let (mut issued, mut last) = (0u64, u64::MAX);
        for n in 0..TAIL_HEIGHT {
            let r = subsidy_atoms(n, issued);
            assert!(r <= last && r >= TAIL_ATOMS);
            issued += r;
            last = r;
            if n == 105_119 {
                // First year: under 12% of what is issued before the tail.
                assert_eq!(issued, 310_077_681_917_691);
            }
        }
        assert_eq!(issued, 2_641_752_402_451_698);
    }
    #[test]
    fn cap_ends_the_tail_exactly() {
        assert_eq!(subsidy_atoms(TAIL_HEIGHT, MAX_SUPPLY_ATOMS - 5), 5);
        assert_eq!(subsidy_atoms(TAIL_HEIGHT, MAX_SUPPLY_ATOMS), 0);
    }
}
