"""Check Cook's local workspace export against a separately retained digest.
Usage: python3 tools/cook_audit.py snapshot.json EXPECTED_SHA256
This detects file changes only. Never commit snapshots or upload them to a node.
"""
import argparse
import hashlib
import json
from pathlib import Path


def verify(raw, expected):
    if hashlib.sha256(raw).hexdigest() != expected.lower():
        raise ValueError("Snapshot digest mismatch")
    data = json.loads(raw)
    if (not isinstance(data, dict)
            or data.get("format") != "cook-snapshot-v1"
            or data.get("mode") != "workspace"
            or not isinstance(data.get("state"), dict)
            or not isinstance(data.get("records"), list)
            or not isinstance(data.get("exportedAt"), str)):
        raise ValueError("Expected Cook workspace snapshot")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshot", type=Path)
    parser.add_argument("digest", help="SHA-256 saved independently at export")
    args = parser.parse_args()
    try:
        verify(args.snapshot.read_bytes(), args.digest)
    except (ValueError, OSError, RecursionError):
        parser.exit(1, "Unreadable, changed or unsupported workspace snapshot.\n")
    print("Digest matches. Origin and completeness are unverified.")
