#!/usr/bin/env python3
"""A made-up recording: retagging keeps its commitment, damage loses it."""
import importlib.util
from pathlib import Path
import subprocess as sp
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("ded", HERE / "check-dedication.py")
ded = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ded)


def fails(path, want, word):
    try:
        ded.check(path, want)
    except ValueError as e:
        assert word in str(e), e
    else:
        raise AssertionError(f"accepted: {word}")


assert ded.commitment(bytes.fromhex("0aa38e2d9386dd14401f9dfaf711248f"), 35_200_360) == ded.LOVE_ALWAYS
with tempfile.TemporaryDirectory() as tmp:
    a, b, c = (Path(tmp) / n for n in ("a.flac", "b.flac", "c.flac"))
    sp.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "sine=528:r=192000:d=2", "-ac", "2", "-sample_fmt", "s16", a], check=True)
    info = ded.streaminfo(a)
    leaf = ded.commitment(info["md5"], info["samples"])
    assert ded.check(a, leaf)["rate"] == 192000
    sp.run(["ffmpeg", "-v", "error", "-i", a, "-c", "copy", "-metadata", "title=Love Always", b], check=True)
    assert a.read_bytes() != b.read_bytes() and ded.check(b, leaf)["commitment"] == leaf
    fails(a, ded.LOVE_ALWAYS, "different recording")
    raw = bytearray(a.read_bytes())
    raw[len(raw) // 2] ^= 1
    c.write_bytes(raw)
    fails(c, leaf, "")
    c.write_bytes(a.read_bytes()[:-3000])
    fails(c, leaf, "")
    c.write_bytes(b"RIFF" + bytes(60))
    fails(c, leaf, "not a native FLAC")
print("PASS: dedication commitment, retagged copy, damage, truncation, other recording")
