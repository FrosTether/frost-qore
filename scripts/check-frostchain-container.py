#!/usr/bin/env python3
"""Check a FrostChain container (docs/FROSTCHAIN-CONTAINER.md) without the Rust code.

Rebuilds every hash and all 300 seconds of audio with the independent renderer
in frostnote.py. An attached FLAC is compared sample by sample when ffmpeg is
installed. Signatures are counted, not checked: use `soundform verify` for that.
Offline, so it can't say whether the block is on the chain.
"""
import argparse
import hashlib
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile

from frostnote import H, NET, pcm

QOIN = H(b"QOIN/mainnet/WAVEnote-v2/1337013370/3300000008241991/596364/758379/1000000/73/300/172800/0101")
# Networks whose blocks are plain enough to rebuild the wave seed here.
CHAINS = {b"QOIN": (QOIN, b"QOIN_"), b"QTST": (NET, b"QTST_")}
HEADER = struct.Struct("<4s4HI32sQ" + "32s" * 7)
SIZES = {0x0101: (1952, 3309), 0x0102: (32, 7856), 0x0103: (48, 16224), 0x0104: (2592, 4627)}
CONTINUITY = "5f2899a831b149a1b93cc0e9ede1627c95c18a1f93fe6cc61b1ebfc295abce5c"
MAX_BLOCK, MAX_FLAC, MAX_OPUS = 10_240, 60_000_000, 8_000_000


def need(ok, why):
    if not ok:
        raise ValueError(why)


class Reader:
    def __init__(self, data):
        self.data, self.at = data, 0

    def take(self, n):
        part = self.data[self.at:self.at + n]
        need(len(part) == n, "cut short")
        self.at += n
        return part

    def number(self, n):
        return int.from_bytes(self.take(n), "little")


def parse(raw):
    need(HEADER.size == 280 and len(raw) > 312, "cut short")
    body, damage = raw[:-32], raw[-32:]
    need(H(b"FROSTCHAIN/CONTAINER/FILE/1", body) == damage, "damaged")
    r = Reader(body)
    head = r.take(280)
    (magic, version, codec, profile, kind, length, network, height, previous, block,
     seed, payload_hash, *parts) = HEADER.unpack(head)
    need((magic, version, codec, profile, kind) == (b"FCSF", 1, 1, 1, 1), "unknown format, version or codec")
    need(0 < length <= MAX_BLOCK, "payload length")
    flag = r.number(1)
    need(flag in (0, 1), "payload flag")
    payload = r.take(length) if flag else None
    need(payload is None or H(b"FROSTCHAIN/CONTAINER/PAYLOAD/1", payload) == payload_hash, "payload hash")
    signatures = []
    for _ in range(r.number(1)):
        suite = r.number(2)
        need(suite in SIZES, "signature suite")
        key, _ = (r.take(n) for n in SIZES[suite])
        signatures.append((suite, key))
    need(len(signatures) <= 4 and signatures == sorted(set(signatures)), "signature order")
    audio = {}
    for _ in range(r.number(1)):
        which = r.number(2)
        need(which in (1, 2) and which > max(audio, default=0), "attachment order")
        size = r.number(4)
        need(0 < size <= (MAX_FLAC if which == 1 else MAX_OPUS), "attachment length")
        audio[which] = r.take(size)
    need(r.at == len(body), "extra bytes")
    return dict(id=H(b"FROSTCHAIN/CONTAINER/ID/1", head), network=network, height=height, previous=previous,
                block=block, seed=seed, parts=parts, payload=payload, signatures=signatures, audio=audio,
                fingerprint=H(b"FROSTCHAIN/SOUNDFORM/PCM/1", struct.pack("<H", profile), *parts))


def wave_seed(b):
    """Seed and Part A domain of a sealed block on a plain chain, else None."""
    if b[:4] not in CHAINS:
        return None
    net, prefix = CHAINS[b[:4]]
    root = H(b"QDEV_CB", net, b[8:16], b[24:56], b[104:144])
    if b[176:]:
        root = H(b"QDEV_MERKLE", root, H(b"QDEV_TXID", net, b[176:]))
    return net, H(prefix + b"WAVE_V4", net, b[24:56], b[8:24], b[88:96], root), prefix + b"PART_A_V4"


def render(seed, flac):
    """Digests of both cuts, comparing decoded FLAC on the way."""
    parts = [hashlib.sha3_256() for _ in range(3)]
    half = hashlib.sha3_256()
    for second in range(300):
        data = pcm(seed, second)
        need(flac is None or flac.read(len(data)) == data, f"FLAC differs in second {second}")
        parts[(second >= 148) + (second >= 296)].update(data)
        if second < 150:
            half.update(data)
    need(flac is None or not flac.read(1), "FLAC is too long")
    return [p.digest() for p in parts], half.digest()


def check(raw):
    c = parse(raw)
    flac, decoder, checked = c["audio"].get(1), None, "none"
    with tempfile.NamedTemporaryFile(suffix=".flac") as f:
        if flac is not None:
            need(flac[:4] == b"fLaC", "not a FLAC file")
            checked = "not checked, ffmpeg is missing"
            if shutil.which("ffmpeg"):
                f.write(flac)
                f.flush()
                decoder = subprocess.Popen(
                    ["ffmpeg", "-nostdin", "-v", "error", "-xerror", "-protocol_whitelist", "file,pipe",
                     "-f", "flac", "-i", f.name, "-map", "0:a:0", "-f", "s16le", "-c:a", "pcm_s16le", "pipe:1"],
                    stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        try:
            parts, half = render(c["seed"], decoder and decoder.stdout)
            if decoder:
                need(decoder.wait(timeout=30) == 0, "FLAC decoder failed")
                checked = "exact"
        finally:
            if decoder:
                decoder.kill()
                decoder.wait()
                decoder.stdout.close()
    need(parts == c["parts"], "Soundform fingerprint")
    need(parts[2].hex() == CONTINUITY, "continuity tone")
    b, bound = c["payload"], "pruned"
    if b is not None:
        need(int.from_bytes(b[8:16], "little") == c["height"] and b[24:56] == c["previous"]
             and H(b"WAVENOTE_TAPE_A_HDR_V2", b[:104]) == c["block"], "header doesn't describe this block")
        found = wave_seed(b)
        bound = "header matches; this chain's seed rule isn't covered here"
        if found:
            net, seed, domain = found
            need((net, seed) == (c["network"], c["seed"]), "seed belongs to another block")
            need(any(b[144:176]) and H(domain, seed, half, b[144:176]) == b[56:88], "block commits to other audio")
            bound = "matches"
    return dict(container=c["id"].hex(), height=c["height"], block=c["block"].hex(),
                fingerprint=c["fingerprint"].hex(), block_data=bound, flac=checked,
                signatures=f"{len(c['signatures'])} not checked", on_chain="not checked")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("container", type=Path)
    try:
        for key, value in check(p.parse_args().container.read_bytes()).items():
            print(f"{key}={value}")
    except (OSError, ValueError, subprocess.SubprocessError) as e:
        sys.exit(f"Refused: {e}")


if __name__ == "__main__":
    main()
