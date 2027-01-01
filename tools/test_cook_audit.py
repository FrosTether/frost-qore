import hashlib
import json
import unittest
from cook_audit import verify


class CookAuditTest(unittest.TestCase):
    def fixture(self, mode="workspace"):
        return json.dumps({
            "format": "cook-snapshot-v1",
            "mode": mode,
            "exportedAt": "2026-12-31T23:59:00Z",
            "state": {"storeId": "example", "days": {}, "items": [], "menu": []},
            "records": [],
        }).encode()

    def test_accepts_matching_workspace(self):
        raw = self.fixture()
        verify(raw, hashlib.sha256(raw).hexdigest())

    def test_rejects_changed_bytes(self):
        raw = self.fixture()
        with self.assertRaises(ValueError):
            verify(raw + b" ", hashlib.sha256(raw).hexdigest())

    def test_rejects_demo_even_with_correct_hash(self):
        raw = self.fixture("demo")
        with self.assertRaises(ValueError):
            verify(raw, hashlib.sha256(raw).hexdigest())

    def test_rejects_wrong_format_even_with_correct_hash(self):
        raw = b'{"format":"something-else","mode":"workspace"}'
        with self.assertRaises(ValueError):
            verify(raw, hashlib.sha256(raw).hexdigest())


if __name__ == "__main__":
    unittest.main()
