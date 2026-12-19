#!/usr/bin/env python3
"""Check a proposed QOIN mainnet monetary configuration before release.

Candidate values should be exported from the release node, not copied from the
lock. This checks monetary parameters only; it never starts a node, mines a
block, or assumes a mainnet binary has passed other release checks.
"""
import argparse
import json
from pathlib import Path

LOCK = {
  "schema": 1,
  "network": "qoin-mainnet",
  "atoms_per_qoin": 100000000,
  "max_supply_atoms": 3300000008241991,
  "premine_atoms": 0,
  "initial_block_subsidy_atoms": 1337013370,
  "epoch_blocks": 596364,
  "decay_numerator": 758379,
  "decay_denominator": 1000000,
  "active_epochs": 73,
  "terminal_height": 43534572,
  "terminal_subsidy_atoms": 11098978495,
  "coinbase_maturity_blocks": 60
}
FIELDS = LOCK.keys()


def read(path):
    def unique(pairs):
        result = {}
        for key, val in pairs:
            if key in result:
                raise ValueError(f"{path}: duplicate field {key}")
            result[key] = val
        return result

    with path.open(encoding="utf-8") as src:
        obj = json.load(src, object_pairs_hook=unique)
    if type(obj) is not dict or obj.keys() != FIELDS:
        raise ValueError(f"{path}: unexpected or missing monetary fields")
    if type(obj["network"]) is not str:
        raise ValueError(f"{path}: network must be a string")
    for key in FIELDS - {"network"}:
        if type(obj[key]) is not int or not 0 <= obj[key] < 2**64:
            raise ValueError(f"{path}: {key} must be an unsigned 64-bit integer")
    return obj


def verify(lock, candidate):
    if lock["schema"] != 1 or lock["network"] != "qoin-mainnet":
        raise ValueError("unsupported mainnet monetary lock")
    for key in sorted(FIELDS):
        if candidate[key] != lock[key]:
            raise ValueError(f"{key}: candidate {candidate[key]!r}, required {lock[key]!r}")

    epoch_len = lock["epoch_blocks"]
    epochs = lock["active_epochs"]
    num, den = lock["decay_numerator"], lock["decay_denominator"]
    reward = lock["initial_block_subsidy_atoms"]
    if not (epoch_len and 0 < epochs <= 1024 and 0 < num < den and reward):
        raise ValueError("invalid epoch parameters")
    if lock["premine_atoms"] != 0:
        raise ValueError("premine must be zero")
    if lock["terminal_height"] != epoch_len * epochs:
        raise ValueError("terminal height does not follow the last full epoch")
    if lock["atoms_per_qoin"] != 100_000_000 or lock["coinbase_maturity_blocks"] != 60:
        raise ValueError("wrong precision or maturity")
    issued = 0
    cap = lock["max_supply_atoms"]
    for _ in range(epochs):
        if reward == 0:
            raise ValueError("reward reached zero before the terminal block")
        issued += reward * epoch_len
        if issued > cap:
            raise ValueError("epoch schedule exceeds the hard cap")
        reward = reward * num // den
    if issued + lock["terminal_subsidy_atoms"] != cap:
        raise ValueError("terminal subsidy does not reconcile the exact hard cap")
    return cap


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path, help="monetary parameters exported by a release candidate")
    args = parser.parse_args()
    try:
        cap = verify(LOCK, read(args.candidate))
    except (OSError, ValueError) as err:
        parser.exit(1, f"Monetary check failed: {err}\n")
    reward = LOCK["initial_block_subsidy_atoms"]
    print(f"Monetary check passed: first reward {reward} atoms, cap {cap} atoms, no premine.")


if __name__ == "__main__":
    main()
