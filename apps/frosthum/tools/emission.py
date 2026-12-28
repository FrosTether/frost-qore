#!/usr/bin/env python3
"""FrostQoin irrational emission, reference implementation (proposal, test chain only).

    python3 emission.py                 # summary table
    python3 emission.py HEIGHT          # reward at one height, in FQN
    python3 emission.py --check         # run the built-in test vectors

Rule (see ../docs/EMISSION.md):
    reward(0) = 31.33700000 FQN
    reward(n) = max( floor(10^8 * 31.337 * e^(-n/TAU)) , TAIL )   atomic units, 10^8 per FQN
    TAU   = 859,973 blocks, so the reward halves every 5 years 8 months (TAU * ln 2 blocks)
    TAIL  = floor(10^8 / phi) = 0.61803398 FQN, the golden ratio's inverse

e raised to any nonzero rational power is irrational (Lindemann), so from block 1 on
every reward is the first 8 decimals of an irrational number. Python's decimal module rounds exp and ln
correctly, so every machine gets the same digits.
"""
import sys
from decimal import Decimal, getcontext, ROUND_FLOOR

getcontext().prec = 60
COIN = 10**8
START = 3_133_700_000                                  # 31.337 FQN
BLOCKS_PER_YEAR = 365.25 * 24 * 3600 / 300             # 105,192
TAU = 859_973                                          # round(BLOCKS_PER_YEAR * (5 + 8/12) / ln 2)
PHI = (1 + Decimal(5).sqrt()) / 2
TAIL = int((Decimal(COIN) / PHI).to_integral_value(ROUND_FLOOR))   # 61,803,398


def reward(n: int) -> int:
    if n < 0:
        raise ValueError('height must be 0 or more')
    curve = (Decimal(START) * (-(Decimal(n) / TAU)).exp()).to_integral_value(ROUND_FLOOR)
    return max(int(curve), TAIL)


def tail_height() -> int:
    lo, hi = 0, TAU * 40
    while lo < hi:
        mid = (lo + hi) // 2
        if reward(mid) > TAIL: lo = mid + 1
        else: hi = mid
    return lo


def fqn(atomic: int) -> str:
    return f'{atomic // COIN}.{atomic % COIN:08d}'


VECTORS = {0: 3_133_700_000, 1: 3_133_696_356, 596_088: 1_566_849_745, 1_192_176: 783_424_745, 10_000_000: TAIL}


def main():
    if sys.argv[1:] == ['--check']:
        for h, want in VECTORS.items():
            got = reward(h)
            assert got == want, (h, got, want)
        assert TAIL == 61_803_398
        print('PASS emission vectors')
        return
    if len(sys.argv) == 2:
        print(fqn(reward(int(sys.argv[1]))))
        return
    t = tail_height()
    # sum before the tail, in closed form (the floor costs under one unit per block)
    r = (Decimal(-1) / TAU).exp()
    before = Decimal(START) * (1 - r ** t) / (1 - r)
    print(f'start {fqn(START)} FQN, halving time {TAU * Decimal(2).ln():,.0f} blocks (5 y 8 m), tail {fqn(TAIL)} FQN')
    for years in (0, 1, 5 + 8 / 12, 10, 20, 30):
        h = round(years * BLOCKS_PER_YEAR)
        print(f'  year {years:5.2f}  height {h:>10,}  reward {fqn(reward(h))} FQN')
    print(f'tail starts at height {t:,} (year {t / BLOCKS_PER_YEAR:.1f})')
    print(f'about {before / COIN:,.0f} FQN issued before the tail, then {fqn(TAIL * int(BLOCKS_PER_YEAR))} FQN a year')


if __name__ == '__main__':
    main()
