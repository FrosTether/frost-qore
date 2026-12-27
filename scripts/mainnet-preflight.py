#!/usr/bin/env python3
"""Read-only activation gate for the current source checkout; never starts a node.

A successful monetary audit is not authorization to launch. Exit 2 while
release evidence is absent; exit 1 on a locked-rule mismatch. This script
cannot verify running services, private keys, or independent review.
"""
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LOCKED = {
    'INITIAL_REWARD_ATOMS': 1_337_013_370,
    'MAX_SUPPLY_ATOMS': 3_300_000_008_241_991,
    'PREMINE_ATOMS': 0,
    'EPOCH_BLOCKS': 596_364,
    'DECAY_NUM': 758_379,
    'DECAY_DEN': 1_000_000,
    'ACTIVE_EPOCHS': 73,
    'TERMINAL_HEIGHT': 43_534_572,
    'TERMINAL_DUST_ATOMS': 11_098_978_495,
    'COINBASE_MATURITY': 60,
}


def audit(root):
    src = (root / 'crates/qoin-primitives/src/monetary.rs').read_text()
    main = src.split('pub mod mainnet {', 1)[1]
    values = {}
    for name, value in LOCKED.items():
        m = re.search(r'pub const ' + name + r':\s*\w+\s*=\s*([0-9_]+);', main)
        if not m or int(m[1].replace('_', '')) != value:
            raise ValueError('locked rule mismatch: ' + name)
        values[name] = value
    reward = values['INITIAL_REWARD_ATOMS']
    total = values['PREMINE_ATOMS']
    for _ in range(values['ACTIVE_EPOCHS']):
        total += reward * values['EPOCH_BLOCKS']
        reward = reward * values['DECAY_NUM'] // values['DECAY_DEN']
    total += values['TERMINAL_DUST_ATOMS']
    if total != values['MAX_SUPPLY_ATOMS'] or values['TERMINAL_HEIGHT'] != values['ACTIVE_EPOCHS'] * values['EPOCH_BLOCKS']:
        raise ValueError('independent emission total mismatch')
    node = (root / 'crates/qoin-node/src/main.rs').read_text()
    consensus = (root / 'crates/qoin-consensus/src/lib.rs').read_text()
    primitive = (root / 'crates/qoin-primitives/src/lib.rs').read_text()
    match = re.search(r'pub fn mainnet_id\(\) -> Hash\s*\{\s*hash\(&\[b"([^"\\]+)"\]\)', primitive)
    if not match:
        raise ValueError('candidate network-ID derivation changed; review required')
    candidate_network = hashlib.sha3_256(match[1].encode('ascii')).hexdigest()
    fixture = bytes.fromhex((root / 'scripts/rc-genesis.hex').read_text())
    if len(fixture) < 144 or fixture[:4] != b'QOIN' or fixture[24:56].hex() != candidate_network or int.from_bytes(fixture[136:144], 'little') != values['INITIAL_REWARD_ATOMS']:
        raise ValueError('candidate fixture does not match network or subsidy')
    # TapeAHeader stores active_suite_flags at bytes 6..8, little endian.
    # Confirm the actual State::transition rule, not the broad header parser
    # (which accepts historical suites). A monetary pass cannot establish
    # that the pinned genesis satisfies current consensus.
    crypto = (root / 'crates/qoin-crypto/src/lib.rs').read_text()
    suite = re.search(r'pub const ML: u16\s*=\s*(0x[0-9a-fA-F]+);', crypto)
    if not suite or not re.search(r'^\s*\|\|\s*h\.active_suite_flags\s*!=\s*ML\s*$', consensus, re.MULTILINE):
        raise ValueError('active consensus suite rule changed; review required')
    fixture_suite = int.from_bytes(fixture[6:8], 'little')
    active_suite = int(suite[1], 16)
    suite_match = fixture_suite == active_suite
    blockers = []
    if 'rc-genesis.hex' in consensus or 'rc-genesis.hex' in node:
        genesis_blocker = 'Disposable candidate genesis is pinned; publish and approve a distinct production charter and genesis.'
        if not suite_match:
            genesis_blocker += (f' Pinned fixture suite 0x{fixture_suite:04x} conflicts with '
                                f'active consensus suite 0x{active_suite:04x}; full validation fails.')
        blockers.append(genesis_blocker)
    elif not suite_match:
        blockers.append(f'Candidate fixture suite 0x{fixture_suite:04x} conflicts with active consensus suite 0x{active_suite:04x}.')
    limit = re.search(r'const LIMIT: usize = (\d+);', node)
    if limit:
        blockers.append('Node has an entry limit of ' + limit[1] + '; replace bounded in-memory ledger with durable, crash-safe scalable storage.')
    if 'QTST and QOIN-RC stay loopback only' in node:
        blockers.append('Candidate rejects remote peers; implement authenticated, rate-limited production transport.')
    blockers.extend([
        'Independent two-node genesis, PoW, reorg, restart and matured payment verification required.',
        'Private transaction and post-quantum wallet/transport audit evidence required.',
        'Signed release, owner-controlled deployment access and explicit production activation approval required.',
    ])
    return {'monetary_audit': 'PASS', 'max_issued_atoms': total,
            'initial_reward_atoms': values['INITIAL_REWARD_ATOMS'],
            'candidate_network_id': candidate_network,
            'candidate_fixture_block_id': hashlib.sha3_256(b'WAVENOTE_TAPE_A_HDR_V2' + fixture[:104]).hexdigest(),
            'candidate_fixture_active_suite': f'0x{fixture_suite:04x}',
            'consensus_active_suite': f'0x{active_suite:04x}',
            'candidate_fixture_suite_check': 'PASS' if suite_match else 'FAIL',
            'activation': 'BLOCKED', 'blockers': blockers}


def main():
    try:
        result = audit(ROOT)
    except (OSError, ValueError, IndexError) as exc:
        print(json.dumps({'monetary_audit': 'FAIL', 'activation': 'BLOCKED', 'error': str(exc)}, indent=2))
        return 1
    print(json.dumps(result, indent=2))
    return 2


if __name__ == '__main__':
    sys.exit(main())
