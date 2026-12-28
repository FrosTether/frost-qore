#!/usr/bin/env python3
"""Test the independent container checks against the shared vector.

Give the path of a built `soundform` to also cross-check its FLAC with ffmpeg."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("container", HERE / "check-frostchain-container.py")
c = importlib.util.module_from_spec(spec)
spec.loader.exec_module(c)
SOUNDFORM = sys.argv.pop(1) if len(sys.argv) > 1 else None
VECTOR = dict(line.split() for line in (HERE.parent / "test-vectors/soundform-container-v1.txt").read_text().splitlines()
              if not line.startswith("#"))
RAW = bytes.fromhex(VECTOR["container"])


def reseal(body):
    return body + c.H(b"FROSTCHAIN/CONTAINER/FILE/1", body)


class ContainerTests(unittest.TestCase):
    def test_vector(self):
        self.assertEqual(VECTOR["block"], (HERE / "rc-genesis.hex").read_text().strip())
        result = c.check(RAW)
        self.assertEqual((result["container"], result["block"], result["fingerprint"], result["block_data"]),
                         (VECTOR["id"], VECTOR["block_id"], VECTOR["fingerprint"], "matches"))

    def test_damage(self):
        for n in range(len(RAW)):
            bad = bytearray(RAW)
            bad[n] ^= 1
            with self.assertRaises(ValueError):
                c.parse(bytes(bad))
            with self.assertRaises(ValueError):
                c.parse(RAW[:n])
        with self.assertRaisesRegex(ValueError, "extra bytes"):
            c.parse(reseal(RAW[:-32] + b"\0"))

    def test_forged_height(self):
        bad = bytearray(RAW[:-32])
        bad[48] ^= 1
        with self.assertRaisesRegex(ValueError, "describe this block"):
            c.check(reseal(bytes(bad)))

    @unittest.skipUnless(SOUNDFORM and shutil.which("ffmpeg"), "needs soundform and ffmpeg")
    def test_flac_with_ffmpeg(self):
        with tempfile.TemporaryDirectory() as tmp:
            full = Path(tmp) / "full.fcs"
            subprocess.run([SOUNDFORM, "pack", str(HERE / "rc-genesis.hex"), str(full), "--flac"], check=True,
                           stdout=subprocess.DEVNULL)
            raw = full.read_bytes()
            result = c.check(raw)
            self.assertEqual((result["container"], result["flac"]), (VECTOR["id"], "exact"))
            # The audio of another block, in a container that is otherwise right.
            wav = Path(tmp) / "other.wav"
            flac = Path(tmp) / "other.flac"
            tape = Path(SOUNDFORM).with_name("qoin-tape-b")
            subprocess.run([str(tape), "09" * 32, str(wav)], check=True, stdout=subprocess.DEVNULL)
            subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", str(wav), str(flac)], check=True)
            data = flac.read_bytes()
            body = RAW[:-33] + b"\1\1\0" + len(data).to_bytes(4, "little") + data
            with self.assertRaisesRegex(ValueError, "FLAC differs in second 4"):
                c.check(reseal(body))


if __name__ == "__main__":
    unittest.main()
