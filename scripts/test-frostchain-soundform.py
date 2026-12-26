#!/usr/bin/env python3
"""Test detached receipt context, exact FLAC, and lossy/tampered rejection."""
import importlib.util
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import io

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('soundform', HERE / 'frostchain-soundform.py')
s = importlib.util.module_from_spec(spec)
spec.loader.exec_module(s)
CTX = (b'\x11' * 32, 0, b'\x22' * 32, b'\x33' * 32, bytes(32))
EXPECTED = 'e454b0d6fa68cb250e265e4c4ce281ec10d6c5daf0d7996ffd5db96f33ff613f1a76319be05d4c9d7186356bfb93f2c1e8995373caedc687c074590f2906f4eb'

class SoundformTests(unittest.TestCase):
    def test_golden_vector(self):
        self.assertEqual(s.fingerprint(*CTX), EXPECTED)

    def test_context_and_branches(self):
        data = bytes(s.CHUNK_BYTES)
        with patch.object(s, 'pcm', return_value=data), patch.object(s, 'SECONDS', 1):
            expected = s.fingerprint(*CTX)
            for i in range(len(CTX)):
                modified = list(CTX)
                modified[i] = 1 if i == 1 else b'\x99' * 32
                self.assertNotEqual(s.fingerprint(*modified), expected)
            self.assertEqual(s.fingerprint(*CTX, decoded=io.BytesIO(data)), expected)
            for wrong in (b'x' + data[1:], data[:-1], data + b'x'):
                with self.assertRaises(ValueError):
                    s.fingerprint(*CTX, decoded=io.BytesIO(wrong))

    @unittest.skipUnless(shutil.which('ffmpeg') and shutil.which('ffprobe'), 'ffmpeg and ffprobe required')
    def test_lossless_and_lossy_formats(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp)
            raw = p / 'sound.pcm'
            with raw.open('wb') as f:
                for second in range(s.SECONDS):
                    f.write(s.pcm(CTX[-1], second))
            def encode(path, codec, *args):
                subprocess.run(['ffmpeg', '-nostdin', '-v', 'error', '-y', '-f', 's16le',
                                '-ar', str(s.RATE), '-ac', '2', '-i', str(raw),
                                '-c:a', codec, *args, str(path)], check=True)
            a, b, opus, tampered = [p / name for name in ('a.flac','b.flac','listen.opus','tampered.flac')]
            encode(a, 'flac', '-compression_level', '0')
            encode(b, 'flac', '-compression_level', '8')
            self.assertNotEqual(a.read_bytes(), b.read_bytes())
            self.assertEqual(s.verify_flac(a, CTX), EXPECTED)
            self.assertEqual(s.verify_flac(b, CTX), EXPECTED)
            encode(opus, 'libopus', '-b:a', '32k')
            with self.assertRaisesRegex(ValueError, 'FLAC'):
                s.verify_flac(opus, CTX)
            with raw.open('r+b') as f:
                f.seek(100); v = f.read(1); f.seek(100); f.write(bytes([v[0] ^ 1]))
            encode(tampered, 'flac', '-compression_level', '0')
            with self.assertRaisesRegex(ValueError, 'PCM differs'):
                s.verify_flac(tampered, CTX)

if __name__ == '__main__':
    unittest.main()
