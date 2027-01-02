#!/usr/bin/env python3
"""Check canonical JSON -> exact shared TSV and independent envelope expectations.

Pass paths to other checkouts' TSV copies to detect cross-repo fixture drift.
No cryptography or network requests are performed by this integrity script.
"""
import hashlib
import json
from pathlib import Path
import struct
import sys
import zlib

ROOT = Path(__file__).resolve().parents[1]
JSON = ROOT / "test-vectors/fotr-wire-v2.json"
TSV = ROOT / "test-vectors/fotr-wire-v2.tsv"
HEADER = "# case\tcandidate\tfot2_exact_frame\tice_raw_envelope\tice_opus_envelope\thex (- = empty)\n"


def candidate(data):
    for prefix, label in (
        (b"FOT2", "fotr2-session"),
        (b"LSG1", "frozen-lsg1"),
        (b"ICE\x01\x01", "frozen-ice1"),
        (b"FOTR\x01\x01\x01", "fotr1-key-container"),
    ):
        if data.startswith(prefix):
            return label
    return "unknown"


def fot2_exact(data):
    if len(data) < 8 or data[:4] != b"FOT2":
        return False
    length = struct.unpack(">I", data[4:8])[0]
    return 1 <= length <= 2**20 and len(data) == length + 8


def ice_exact(data, in_opus):
    if len(data) < 17 or data[:5] != b"ICE\x01\x01":
        return False
    if data[5] not in (1, 2, 3) or data[6] != int(in_opus) or data[7] != 0:
        return False
    length = struct.unpack(">I", data[8:12])[0]
    crc = struct.unpack(">I", data[-4:])[0]
    return 1 <= length <= 32768 and len(data) == 16 + length and (zlib.crc32(data[:-4]) & 0xFFFFFFFF) == crc


def main():
    obj = json.loads(JSON.read_text(encoding="utf-8"))
    assert obj["format"] == "finux-wire-candidate-fixtures" and obj["revision"] == 1
    assert len(obj["cases"]) == 33
    rows, names = [], set()
    for case in obj["cases"]:
        name = case["id"]
        assert name not in names and name and name.isascii() and not any(c in name for c in "\t\r\n")
        names.add(name)
        data = bytes.fromhex(case["hex"])
        assert data.hex() == case["hex"]
        assert candidate(data) == case["candidate"], name
        for expected, actual in (
            ("fot2_exact_frame", fot2_exact(data)),
            ("ice_raw_envelope", ice_exact(data, False)),
            ("ice_opus_envelope", ice_exact(data, True)),
        ):
            assert case[expected] is actual, f"{name}: {expected}"
        fields = [name, case["candidate"], *("ok" if case[k] else "reject" for k in ("fot2_exact_frame", "ice_raw_envelope", "ice_opus_envelope")), case["hex"] or "-"]
        rows.append("\t".join(fields))
    generated = (HEADER + "\n".join(rows) + "\n").encode("utf-8")
    for name in (TSV, *(Path(p) for p in sys.argv[1:])):
        assert name.read_bytes() == generated, f"fixture drift: {name}"
    print(f"PASS {len(rows)} canonical JSON/hex cases, native envelope expectations, byte-identical TSV copies; sha256={hashlib.sha256(generated).hexdigest()}")


if __name__ == "__main__":
    main()
