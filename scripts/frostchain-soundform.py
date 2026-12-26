#!/usr/bin/env python3
"""Detached FrostChain Soundform receipt, v1 (not a consensus or payment rule).

Use the renderer's existing integer PCM. A verified receipt proves equality to
that reconstruction, not that a block is valid. Obtain the context and seed
from an independently validated chain. The block ID is bound here only after
settlement; do not insert this digest into the block it identifies.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import sys

from frostnote import pcm, RATE

DOMAIN = b'FROSTCHAIN/SOUNDFORM/PCM/RECEIPT/V1\x00'
SECONDS = 300
FRAME_BYTES = 4
CHUNK_BYTES = RATE * FRAME_BYTES


def header(network, height, previous, block, seed):
    if any(len(x) != 32 for x in (network, previous, block, seed)):
        raise ValueError('network, previous, block and seed must each be 32 bytes')
    if not 0 <= height < 1 << 64:
        raise ValueError('height outside u64')
    return DOMAIN + struct.pack('<H32sQ32s32s32sIHHQ', 1, network, height,
                                previous, block, seed, RATE, 2, 16, RATE * SECONDS)


def fingerprint(network, height, previous, block, seed, decoded=None):
    """Hash one second at a time; optionally compare exact decoded PCM."""
    h = hashlib.sha3_512(header(network, height, previous, block, seed))
    for second in range(SECONDS):
        expected = pcm(seed, second)
        if len(expected) != CHUNK_BYTES:
            raise ValueError('renderer length mismatch')
        if decoded is not None and decoded.read(CHUNK_BYTES) != expected:
            raise ValueError(f'PCM differs at second {second}')
        h.update(expected)
    if decoded is not None and decoded.read(1):
        raise ValueError('unexpected trailing PCM')
    return h.hexdigest()


def verify_flac(path, context):
    path = Path(path).resolve(strict=True)
    if not path.is_file() or path.stat().st_size > 60_000_000:
        raise ValueError('invalid or oversized local FLAC')
    with path.open('rb') as stream:
        if stream.read(4) != b'fLaC':
            raise ValueError('expected native FLAC, not Opus or another format')
    info = subprocess.run(['ffprobe', '-v', 'error', '-protocol_whitelist', 'file,pipe',
                           '-select_streams', 'a', '-show_streams', '-of', 'json', str(path)],
                          check=True, capture_output=True, timeout=15)
    streams = json.loads(info.stdout)['streams']
    if len(streams) != 1:
        raise ValueError('exactly one FLAC audio stream is required')
    stream = streams[0]
    if (stream.get('codec_name'), stream.get('sample_rate'), stream.get('channels'),
        stream.get('bits_per_raw_sample')) != ('flac', str(RATE), 2, '16'):
        raise ValueError('expected 48 kHz, stereo, 16-bit FLAC')
    # No resampling, channel conversion, or lossy encoding. Decoder is a child
    # process with bounded output consumed in fixed chunks. No network access.
    child = subprocess.Popen(['ffmpeg', '-nostdin', '-v', 'error', '-xerror',
                              '-protocol_whitelist', 'file,pipe', '-i', str(path),
                              '-map', '0:a:0', '-f', 's16le', '-c:a', 'pcm_s16le', 'pipe:1'],
                             stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        digest = fingerprint(*context, decoded=child.stdout)
        if child.wait(timeout=15):
            raise ValueError('FLAC decoder failed')
        return digest
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        child.stdout.close()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for key in ('network', 'previous', 'block', 'seed'):
        p.add_argument('--' + key, required=True, type=bytes.fromhex)
    p.add_argument('--height', type=int, required=True)
    p.add_argument('--flac', type=Path, help='optional local FLAC to verify')
    a = p.parse_args()
    ctx = (a.network, a.height, a.previous, a.block, a.seed)
    try:
        digest = verify_flac(a.flac, ctx) if a.flac else fingerprint(*ctx)
    except (ValueError, OSError, subprocess.SubprocessError, KeyError) as exc:
        print(str(exc), file=sys.stderr)
        return 1
    print(json.dumps({'format': 'frostchain-soundform-receipt-v1', 'hash': 'SHA3-512',
                      'network': a.network.hex(), 'height': a.height,
                      'previous': a.previous.hex(), 'block': a.block.hex(),
                      'seed': a.seed.hex(), 'frames': RATE * SECONDS,
                      'fingerprint': digest, 'consensus_verified': False}))
    return 0


if __name__ == '__main__':
    sys.exit(main())
