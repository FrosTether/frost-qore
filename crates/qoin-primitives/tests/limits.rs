use qoin_primitives::asert::*;
const MAX: U256 = U256([u64::MAX; 4]);
#[test]
fn numeric_order() {
    assert!(U256([0, 1, 0, 0]) > U256([u64::MAX, 0, 0, 0]))
}
#[test]
fn numeric_clamp() {
    let max = U256([0, 1, 0, 0]);
    assert_eq!(next_asert_target(U256::ONE, 300, 0, max), U256::ONE)
}
#[test]
fn right_shift_overflow() {
    assert_eq!(
        next_asert_target(U256([0, 0, 0, 1 << 63]), 173100, 0, MAX),
        MAX
    )
}
#[test]
fn positive_shift_wrap() {
    assert_eq!(
        next_asert_target(
            U256::ONE,
            300 + ASERT_HALF_LIFE * ((1i64 << 32) + 16),
            0,
            MAX
        ),
        MAX
    )
}
#[test]
fn negative_shift_wrap() {
    assert_eq!(
        next_asert_target(
            U256([42, 0, 0, 0]),
            300 - ASERT_HALF_LIFE * (1i64 << 32),
            0,
            MAX
        ),
        U256::ONE
    )
}
#[test]
fn signed_floor() {
    let anchor = U256([1 << 32, 0, 0, 0]);
    assert_eq!(
        next_asert_target(anchor, 299, 0, MAX),
        U256([131071 << 15, 0, 0, 0])
    );
    assert_eq!(next_asert_target(anchor, i64::MAX, i64::MIN, MAX), MAX);
    assert_eq!(
        next_asert_target(anchor, i64::MIN, i64::MAX, MAX),
        U256::ONE
    );
}

#[test]
fn exact_shift_boundaries() {
    for bit in 0..256 {
        let mut limbs = [0u64; 4];
        limbs[bit / 64] = 1 << (bit % 64);
        let target = U256(limbs);
        let delta = bit as i64 * ASERT_HALF_LIFE;
        assert_eq!(next_asert_target(U256::ONE, 300 + delta, 0, MAX), target);
        assert_eq!(next_asert_target(target, 300 - delta, 0, MAX), U256::ONE);
    }
    assert_eq!(next_asert_target(MAX, 300, 0, MAX), MAX);
    assert_eq!(
        next_asert_target(U256::ONE, 300 + 256 * ASERT_HALF_LIFE, 0, MAX),
        MAX
    );
}
