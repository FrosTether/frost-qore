#![allow(clippy::needless_range_loop)]
pub const TARGET_BLOCK_SPACING: i64 = 300;
pub const ASERT_HALF_LIFE: i64 = 172_800;

/// How a network steers its difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pace {
    /// Average seconds between blocks that ASERT aims for.
    pub spacing: i64,
    /// Seconds ahead of or behind schedule that double or halve difficulty.
    pub half_life: i64,
}
/// Aims for the 300-second minimum itself, so a chain is never early and
/// difficulty can only fall. Kept for the older test networks.
pub const ORIGINAL_PACE: Pace = Pace { spacing: TARGET_BLOCK_SPACING, half_life: ASERT_HALF_LIFE };
/// Owner's choice, Dec 28 2026: keep the 300-second minimum and aim for 330.
/// A block is at most 30 s early, so the half-life is one hour: 120 blocks in
/// a row at the minimum double the difficulty. At two days it would take 5,760.
pub const STEERED_PACE: Pace = Pace { spacing: 330, half_life: 3_600 };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct U256(pub [u64; 4]);

impl Ord for U256 {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }
}
impl PartialOrd for U256 {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl U256 {
    pub const ZERO: Self = Self([0, 0, 0, 0]);
    pub const ONE: Self = Self([1, 0, 0, 0]);

    pub fn from_be_bytes(bytes: [u8; 32]) -> Self {
        let mut limbs = [0u64; 4];
        for i in 0..4 {
            let start = (3 - i) * 8;
            limbs[i] = u64::from_be_bytes(bytes[start..start + 8].try_into().unwrap());
        }
        Self(limbs)
    }

    pub fn to_be_bytes(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        for i in 0..4 {
            let start = (3 - i) * 8;
            out[start..start + 8].copy_from_slice(&self.0[i].to_be_bytes());
        }
        out
    }

    fn mul_u64(self, rhs: u64) -> [u64; 5] {
        let mut out = [0u64; 5];
        let mut carry: u128 = 0;
        for i in 0..4 {
            let prod = (self.0[i] as u128) * (rhs as u128) + carry;
            out[i] = prod as u64;
            carry = prod >> 64;
        }
        out[4] = carry as u64;
        out
    }
}

pub fn next_asert_target(
    anchor_target: U256,
    time_delta: i64,
    height_delta: i64,
    max_target: U256,
) -> U256 {
    paced_target(ORIGINAL_PACE, anchor_target, time_delta, height_delta, max_target)
}

pub fn paced_target(
    pace: Pace,
    anchor_target: U256,
    time_delta: i64,
    height_delta: i64,
    max_target: U256,
) -> U256 {
    let num: i128 =
        (time_delta as i128 - (pace.spacing as i128) * (height_delta as i128 + 1)) * 65_536;
    let exponent: i128 = num.div_euclid(pace.half_life as i128);
    let shifts: i64 = (exponent >> 16) as i64;
    let frac: u128 = (exponent - ((shifts as i128) << 16)) as u128;

    let factor: u64 = 65_536
        + (((195_766_423_245_049_u128 * frac
            + 971_821_376_u128 * frac * frac
            + 5_127_u128 * frac * frac * frac
            + (1_u128 << 47))
            >> 48) as u64);

    let prod = anchor_target.mul_u64(factor);
    let net_shift: i64 = shifts - 16;

    let result = if net_shift >= 0 {
        if net_shift >= 256 {
            return max_target;
        }
        match shl_320_to_256(prod, net_shift as u32) {
            Some(val) => val,
            None => return max_target,
        }
    } else {
        if net_shift <= -320 {
            return U256::ONE;
        }
        let s = (-net_shift) as u32;
        if s < 64 && (prod[4] >> s) != 0 {
            return max_target;
        }
        shr_320_to_256(prod, s)
    };

    if result == U256::ZERO {
        U256::ONE
    } else if result > max_target {
        max_target
    } else {
        result
    }
}

fn shl_320_to_256(limbs: [u64; 5], shift: u32) -> Option<U256> {
    let word_shift = (shift / 64) as usize;
    let bit_shift = shift % 64;
    let mut out = [0u64; 4];
    for i in 0..5 {
        if limbs[i] == 0 {
            continue;
        }
        let dst = i + word_shift;
        if dst >= 4 {
            return None;
        }
        out[dst] |= limbs[i] << bit_shift;
        if bit_shift > 0 {
            let hi = limbs[i] >> (64 - bit_shift);
            if hi != 0 {
                if dst + 1 >= 4 {
                    return None;
                }
                out[dst + 1] |= hi;
            }
        }
    }
    Some(U256(out))
}

fn shr_320_to_256(limbs: [u64; 5], shift: u32) -> U256 {
    let word_shift = (shift / 64) as usize;
    let bit_shift = shift % 64;
    let mut out = [0u64; 4];
    for i in 0..4 {
        let src = i + word_shift;
        if src >= 5 {
            break;
        }
        let mut val = limbs[src] >> bit_shift;
        if bit_shift > 0 && src + 1 < 5 {
            val |= limbs[src + 1] << (64 - bit_shift);
        }
        out[i] = val;
    }
    U256(out)
}
// 6 ASERT cases (anchor=0x00000fff...fff, max_t=0x0000ffff...fff):
// (300, 0)     -> 00000fffffffffffffffffffffffffffffffffffffffffffffffffffffffffff
// (3300, 10)   -> 00000fffffffffffffffffffffffffffffffffffffffffffffffffffffffffff
// (15000, 100) -> 00000f0c8fffffffffffffffffffffffffffffffffffffffffffffffffffffff
// (0, 575)     -> 000007ffffffffffffffffffffffffffffffffffffffffffffffffffffffffff
// (173100, 0)  -> 00001ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffe
// (-300, 0)    -> 00000ff627ffffffffffffffffffffffffffffffffffffffffffffffffffffff
