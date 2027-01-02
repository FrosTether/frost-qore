#!/usr/bin/env python3
"""Check a FLAC against a recording commitment without loading it into memory.

    python3 scripts/check-dedication.py FILE.flac [COMMITMENT]

Needs ffmpeg. The commitment covers the decoded sound (the MD5 and sample count
in STREAMINFO), never the file's bytes, so tags and repacking do not matter.
"""
import hashlib
import subprocess
import sys

LOVE_ALWAYS = "6214f1318d1aa0656cfbf519369f8a6f5331d223b605bbde3e44ad445d1c7e62"


def streaminfo(path):
    with open(path, "rb") as f:
        head = f.read(42)
    if len(head) != 42 or head[:4] != b"fLaC" or head[4] & 0x7F or int.from_bytes(head[5:8], "big") != 34:
        raise ValueError("not a native FLAC file")
    packed = int.from_bytes(head[18:26], "big")
    info = {"rate": packed >> 44, "channels": (packed >> 41 & 7) + 1, "bits": (packed >> 36 & 31) + 1,
            "samples": packed & (1 << 36) - 1, "md5": head[26:42]}
    if info["bits"] != 16 or not info["samples"] or not any(info["md5"]):
        raise ValueError("needs 16-bit audio with a sample count and MD5")
    return info


def commitment(md5, samples):
    return hashlib.sha3_256(b"FROSTCHAIN/LOVE_ALWAYS/v1" + md5 + samples.to_bytes(8, "big")).hexdigest()


def check(path, want=LOVE_ALWAYS):
    info = streaminfo(path)
    proc = subprocess.Popen(["ffmpeg", "-v", "error", "-xerror", "-i", f"file:{path}", "-map", "0:a:0", "-c:a", "pcm_s16le", "-f", "s16le", "-"],
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
    md5, sha3, size = hashlib.md5(), hashlib.sha3_256(), 0
    while chunk := proc.stdout.read(1 << 16):
        md5.update(chunk)
        sha3.update(chunk)
        size += len(chunk)
    if proc.wait():
        raise ValueError("the audio does not decode cleanly")
    if size != info["samples"] * info["channels"] * 2 or md5.digest() != info["md5"]:
        raise ValueError("the decoded audio does not match its own header")
    leaf = commitment(info["md5"], info["samples"])
    if leaf != want:
        raise ValueError(f"a different recording: {leaf}")
    return {**info, "md5": info["md5"].hex(), "pcm_sha3_256": sha3.hexdigest(), "commitment": leaf}


if __name__ == "__main__":
    try:
        for name, value in check(*sys.argv[1:3]).items():
            print(f"{name}={value}")
    except (OSError, ValueError) as e:
        sys.exit(f"FAIL {e}")
