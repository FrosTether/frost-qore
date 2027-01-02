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
    'MAX_SUPPLY_ATOMS': 3_300_000_000_000_000,
    'PREMINE_ATOMS': 0,
    'EPOCH_BLOCKS': 596_364,
    'DECAY_NUM': 758_379,
    'DECAY_DEN': 1_000_000,
    'ACTIVE_EPOCHS': 73,
    'TERMINAL_HEIGHT': 43_534_572,
    'TERMINAL_DUST_ATOMS': 11_090_736_504,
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
    for part in ('/3300000000000000/', '/min300-aim330-half3600/', '/0104'):
        if part not in match[1]:
            raise ValueError('mainnet network id does not spell out ' + part.strip('/'))
    retired = re.search(r'pub fn rc_id\(\) -> Hash\s*\{\s*hash\(&\[b"([^"\\]+)"\]\)', primitive)
    if not retired:
        raise ValueError('retired QOIN-RC id derivation changed; review required')
    retired_network = hashlib.sha3_256(retired[1].encode('ascii')).hexdigest()
    if retired_network == candidate_network:
        raise ValueError('mainnet still uses the retired QOIN-RC id')
    # The retired RC fixture stays as test data; it must name the retired id, never mainnet.
    fixture = bytes.fromhex((root / 'scripts/rc-genesis.hex').read_text())
    if len(fixture) < 144 or fixture[:4] != b'QOIN' or fixture[24:56].hex() != retired_network or int.from_bytes(fixture[136:144], 'little') != values['INITIAL_REWARD_ATOMS']:
        raise ValueError('retired RC fixture does not match its network or subsidy')
    blockers = []
    if 'rc-genesis.hex' in node:
        blockers.append('Node still loads the disposable RC genesis; remove it.')
    if 'const MAINNET_GENESIS: Option<&str> = None;' in consensus:
        blockers.append('No QOIN mainnet genesis is pinned yet; make one only after review, then pin it.')
    limit = re.search(r'const LIMIT: usize = (\d+);', node)
    if limit:
        blockers.append('Node has an entry limit of ' + limit[1] + '; replace bounded in-memory ledger with durable, crash-safe scalable storage.')
    elif 'mod store;' not in node:
        blockers.append('Node has no durable block store; replace bounded in-memory ledger with durable, crash-safe scalable storage.')
    if 'QTST and QOIN-RC stay loopback only' in node or 'mod peers;' not in node:
        blockers.append('Candidate rejects remote peers; implement authenticated, rate-limited production transport.')
    elif 'check_peers(net,' not in node or 'this network only follows fotr://' not in node:
        blockers.append('Candidate could follow plain peers; keep it on sealed peers with named keys.')
    blockers.extend([
        'Independent two-node genesis, PoW, reorg, restart and matured payment verification required.',
        'Private transaction and post-quantum wallet/transport audit evidence required.',
        'Signed release, owner-controlled deployment access and explicit production activation approval required.',
    ])
    return {'monetary_audit': 'PASS', 'max_issued_atoms': total,
            'initial_reward_atoms': values['INITIAL_REWARD_ATOMS'],
            'candidate_network_id': candidate_network,
            'candidate_fixture_block_id': hashlib.sha3_256(b'WAVENOTE_TAPE_A_HDR_V2' + fixture[:104]).hexdigest(),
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
