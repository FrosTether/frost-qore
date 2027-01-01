pub const ATOMS_PER_QOIN: u64 = 100_000_000;
pub const MAX_SUPPLY_ATOMS: u64 = 3_300_000_000_000_000;
// One schedule for every network (owner's choice, Dec 19 2026): the
// WAVEnote V2 values in `mainnet` below. The old development schedule
// (13.37082420 over 36 epochs) is retired.
pub const INITIAL_REWARD_ATOMS: u64 = 1_337_013_370;
pub const EPOCH_BLOCKS: u64 = 596_364;
pub const DECAY_NUM: u128 = 758_379;
pub const DECAY_DEN: u128 = 1_000_000;
pub const ACTIVE_EPOCHS: usize = 73;
pub const TERMINAL_HEIGHT: u64 = 43_534_572;
pub const TERMINAL_DUST_ATOMS: u64 = 11_090_736_504;
pub const COINBASE_MATURITY: u64 = 60;

pub const EPOCH_REWARDS: [u64; ACTIVE_EPOCHS] = {
    let mut table = [0u64; ACTIVE_EPOCHS];
    let mut r = INITIAL_REWARD_ATOMS;
    let mut i = 0;
    while i < ACTIVE_EPOCHS {
        table[i] = r;
        r = ((r as u128 * DECAY_NUM) / DECAY_DEN) as u64;
        i += 1;
    }
    table
};

#[inline]
pub const fn block_subsidy_atoms(height: u64) -> u64 {
    if height > TERMINAL_HEIGHT {
        return 0;
    }
    if height == TERMINAL_HEIGHT {
        return TERMINAL_DUST_ATOMS;
    }
    let epoch = (height / EPOCH_BLOCKS) as usize;
    if epoch < ACTIVE_EPOCHS {
        EPOCH_REWARDS[epoch]
    } else {
        0
    }
}

#[inline]
pub fn validate_coinbase_payout(height: u64, fees_atoms: u64, coinbase_out_atoms: u64) -> bool {
    let subsidy = block_subsidy_atoms(height);
    match subsidy.checked_add(fees_atoms) {
        Some(max_allowed) => coinbase_out_atoms <= max_allowed,
        None => false,
    }
}
pub fn validate_outputs(height: u64, fees: u64, outputs: &[u64]) -> bool {
    outputs
        .iter()
        .copied()
        .try_fold(0u64, u64::checked_add)
        .is_some_and(|sum| validate_coinbase_payout(height, fees, sum))
}
pub fn display(atoms: u64) -> String {
    format!("{}.{:08}", atoms / ATOMS_PER_QOIN, atoms % ATOMS_PER_QOIN)
}

/// Locked QOIN mainnet monetary parameters. The schedule above now uses the
/// same values. This module does not select a network or
/// authorize a genesis block: node validation must also verify PoW and identity.
pub mod mainnet {
    pub const INITIAL_REWARD_ATOMS: u64 = 1_337_013_370;
    pub const MAX_SUPPLY_ATOMS: u64 = 3_300_000_000_000_000;
    pub const PREMINE_ATOMS: u64 = 0;
    pub const ATOMS_PER_QOIN: u64 = 100_000_000;
    pub const EPOCH_BLOCKS: u64 = 596_364;
    pub const DECAY_NUM: u128 = 758_379;
    pub const DECAY_DEN: u128 = 1_000_000;
    pub const ACTIVE_EPOCHS: usize = 73;
    pub const TERMINAL_HEIGHT: u64 = 43_534_572;
    pub const TERMINAL_DUST_ATOMS: u64 = 11_090_736_504;
    pub const COINBASE_MATURITY: u64 = 60;

    pub const EPOCH_REWARDS: [u64; ACTIVE_EPOCHS] = {
        let mut result = [0; ACTIVE_EPOCHS];
        let mut i = 0;
        let mut reward = INITIAL_REWARD_ATOMS;
        while i < ACTIVE_EPOCHS {
            result[i] = reward;
            reward = ((reward as u128 * DECAY_NUM) / DECAY_DEN) as u64;
            i += 1;
        }
        result
    };

    const _: () = {
        assert!(TERMINAL_HEIGHT == ACTIVE_EPOCHS as u64 * EPOCH_BLOCKS);
        let mut issued = PREMINE_ATOMS + TERMINAL_DUST_ATOMS;
        let mut i = 0;
        while i < ACTIVE_EPOCHS {
            issued += EPOCH_REWARDS[i] * EPOCH_BLOCKS;
            i += 1;
        }
        assert!(issued == MAX_SUPPLY_ATOMS);
    };

    pub const fn block_subsidy_atoms(height: u64) -> u64 {
        if height < TERMINAL_HEIGHT {
            EPOCH_REWARDS[(height / EPOCH_BLOCKS) as usize]
        } else if height == TERMINAL_HEIGHT {
            TERMINAL_DUST_ATOMS
        } else {
            0
        }
    }

    /// Apply the monetary checks to a candidate coinbase. Prior issuance is from
    /// its validated parent branch. Fees aren't new issuance. A short coinbase
    /// cannot decrease historical issuance; unclaimed fees may be burned.
    pub fn issued_after_coinbase(
        height: u64,
        fees_atoms: u64,
        coinbase_out_atoms: u64,
        previously_issued: u64,
    ) -> Option<u64> {
        if height == 0 && (previously_issued != PREMINE_ATOMS || fees_atoms != 0) {
            return None;
        }
        if coinbase_out_atoms > block_subsidy_atoms(height).checked_add(fees_atoms)? {
            return None;
        }
        let issued = previously_issued
            .checked_add(coinbase_out_atoms.saturating_sub(fees_atoms))?;
        (issued <= MAX_SUPPLY_ATOMS).then_some(issued)
    }

    const _: () = {
        assert!(MAX_SUPPLY_ATOMS == super::MAX_SUPPLY_ATOMS);
        assert!(INITIAL_REWARD_ATOMS == super::INITIAL_REWARD_ATOMS);
        assert!(TERMINAL_HEIGHT == super::TERMINAL_HEIGHT);
        assert!(TERMINAL_DUST_ATOMS == super::TERMINAL_DUST_ATOMS);
        assert!(ACTIVE_EPOCHS == super::ACTIVE_EPOCHS);
    };

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn first_block_is_not_a_premine() {
            assert_eq!(block_subsidy_atoms(0), 1_337_013_370);
            assert_eq!(
                issued_after_coinbase(0, 0, INITIAL_REWARD_ATOMS, 0),
                Some(INITIAL_REWARD_ATOMS)
            );
            assert_eq!(issued_after_coinbase(0, 0, 1_337_082_420, 0), None);
            assert_eq!(issued_after_coinbase(0, 0, 1_337_133_700, 0), None);
            assert_eq!(issued_after_coinbase(0, 0, INITIAL_REWARD_ATOMS, 1), None);
            assert_eq!(issued_after_coinbase(0, 1, INITIAL_REWARD_ATOMS, 0), None);
            assert_eq!(super::super::block_subsidy_atoms(0), 1_337_013_370);
        }

        #[test]
        fn era_boundaries_and_exact_cap() {
            let mut full = 0u64;
            for (epoch, reward) in EPOCH_REWARDS.into_iter().enumerate() {
                let first = epoch as u64 * EPOCH_BLOCKS;
                assert_eq!(block_subsidy_atoms(first), reward);
                assert_eq!(block_subsidy_atoms(first + EPOCH_BLOCKS - 1), reward);
                full += reward * EPOCH_BLOCKS;
            }
            assert_eq!(full, 3_299_988_909_263_496);
            assert_eq!(MAX_SUPPLY_ATOMS, 33_000_000 * ATOMS_PER_QOIN);
            assert_eq!(block_subsidy_atoms(TERMINAL_HEIGHT), 11_090_736_504);
            for excess in [1, 8_241_991] {
                let over = TERMINAL_DUST_ATOMS + excess;
                assert_eq!(issued_after_coinbase(TERMINAL_HEIGHT, 0, over, full), None);
                assert!(!super::super::validate_coinbase_payout(TERMINAL_HEIGHT, 0, over));
            }
            assert_eq!(
                issued_after_coinbase(TERMINAL_HEIGHT, 0, TERMINAL_DUST_ATOMS, full),
                Some(MAX_SUPPLY_ATOMS)
            );
            assert_eq!(block_subsidy_atoms(TERMINAL_HEIGHT + 1), 0);
            assert_eq!(block_subsidy_atoms(u64::MAX), 0);
        }

        #[test]
        fn fees_and_overflow_do_not_increase_cap() {
            assert_eq!(
                issued_after_coinbase(TERMINAL_HEIGHT + 1, 900, 900, MAX_SUPPLY_ATOMS),
                Some(MAX_SUPPLY_ATOMS)
            );
            assert_eq!(
                issued_after_coinbase(TERMINAL_HEIGHT + 1, 900, 899, MAX_SUPPLY_ATOMS),
                Some(MAX_SUPPLY_ATOMS)
            );
            assert_eq!(
                issued_after_coinbase(TERMINAL_HEIGHT + 1, 900, 901, MAX_SUPPLY_ATOMS),
                None
            );
            assert_eq!(issued_after_coinbase(1, 0, 1, MAX_SUPPLY_ATOMS), None);
            assert_eq!(issued_after_coinbase(1, u64::MAX, 0, 0), None);
        }
    }
}
