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
         'crates/qoin-node/src/main.rs', 'crates/qoin-consensus/src/lib.rs',
         'crates/qoin-crypto/src/lib.rs', 'scripts/rc-genesis.hex']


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
        self.assertEqual(result['max_issued_atoms'], 3_300_000_008_241_991)
        self.assertEqual(result['activation'], 'BLOCKED')
        self.assertTrue(any('512' in x for x in result['blockers']))

    def test_stale_candidate_suite_is_a_distinct_activation_blocker(self):
        result = preflight.audit(self.root)
        self.assertEqual(result['monetary_audit'], 'PASS')
        self.assertEqual(result['candidate_fixture_active_suite'], '0x0101')
        self.assertEqual(result['consensus_active_suite'], '0x0104')
        self.assertEqual(result['candidate_fixture_suite_check'], 'FAIL')
        self.assertEqual(result['activation'], 'BLOCKED')
        self.assertEqual(len(result['blockers']), 6)
        self.assertIn('full validation fails', result['blockers'][0])

    def test_matching_suite_is_not_full_genesis_validation(self):
        # Deliberately alter only a disposable copy. A suite check PASS does
        # not verify Merkle, PoW or charter, and never authorizes activation.
        file = self.root / FILES[-1]
        raw = bytearray.fromhex(file.read_text())
        raw[6:8] = (0x0104).to_bytes(2, 'little')
        file.write_text(raw.hex())
        result = preflight.audit(self.root)
        self.assertEqual(result['candidate_fixture_suite_check'], 'PASS')
        self.assertEqual(result['activation'], 'BLOCKED')
        self.assertEqual(len(result['blockers']), 6)

    def test_changed_suite_rule_requires_review(self):
        file = self.root / 'crates/qoin-consensus/src/lib.rs'
        file.write_text(file.read_text().replace('h.active_suite_flags != ML', 'h.active_suite_flags == ML'))
        with self.assertRaisesRegex(ValueError, 'active consensus suite rule'):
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
