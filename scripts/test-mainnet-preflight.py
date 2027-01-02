#!/usr/bin/env python3
"""Independent preflight regressions; no node, network or wallet access."""
import importlib.util
import pathlib
import shutil
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('preflight', HERE / 'mainnet-preflight.py')
preflight = importlib.util.module_from_spec(spec)
spec.loader.exec_module(preflight)
FILES = ['crates/qoin-primitives/src/monetary.rs', 'crates/qoin-primitives/src/lib.rs',
         'crates/qoin-node/src/main.rs', 'crates/qoin-consensus/src/lib.rs', 'scripts/rc-genesis.hex']


class Preflight(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = pathlib.Path(self.temp.name)
        for name in FILES:
            dst = self.root / name
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(HERE.parent / name, dst)

    def test_exact_cap_and_candidate_blocked(self):
        result = preflight.audit(self.root)
        self.assertEqual(result['max_issued_atoms'], 3_300_000_000_000_000)
        self.assertEqual(result['activation'], 'BLOCKED')
        self.assertFalse(any('entry limit' in x for x in result['blockers']))
        self.assertTrue(any('No QOIN mainnet genesis' in x for x in result['blockers']))
        self.assertNotEqual(result['candidate_network_id'], '909ad77603c2b2c42be20b092522b460be27abfc87fd05c691b16d9e023481ff')

    def test_old_mainnet_id_rejected(self):
        file = self.root / FILES[1]
        file.write_text(file.read_text().replace('/0104"', '/0101"'))
        with self.assertRaisesRegex(ValueError, '0104'):
            preflight.audit(self.root)

    def test_changed_reward_rejected(self):
        file = self.root / FILES[0]
        file.write_text(file.read_text().replace('1_337_013_370', '1_337_082_420'))
        with self.assertRaisesRegex(ValueError, 'INITIAL_REWARD_ATOMS'):
            preflight.audit(self.root)

    def test_changed_fixture_payout_rejected(self):
        file = self.root / FILES[-1]
        raw = bytearray.fromhex(file.read_text())
        raw[136] ^= 1
        file.write_text(raw.hex())
        with self.assertRaisesRegex(ValueError, 'fixture'):
            preflight.audit(self.root)

    def test_altered_network_rejected(self):
        file = self.root / FILES[-1]
        raw = bytearray.fromhex(file.read_text())
        raw[24] ^= 1
        file.write_text(raw.hex())
        with self.assertRaisesRegex(ValueError, 'fixture'):
            preflight.audit(self.root)

if __name__ == '__main__':
    unittest.main()
