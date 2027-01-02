"""Frostnote FN1. Audit Finux QOIN QTST v4 audio offline or against the active local chain."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import socket
import wave
import numpy as np


def H(*parts):
    h = hashlib.sha3_256()
    for part in parts:
        h.update(part)
    return h.digest()


NET = H(b"QOIN/QTST/v6/frostsync40/1337013370/1797465600/201fffff/300/172800/spend-window-3/sine-window-288")
LUT_PATH = Path(__file__).resolve().parents[1] / "crates/qoin-primitives/src/q_lut.rs"
LUT = np.fromstring(LUT_PATH.read_text().split("= [")[1].split("]")[0].strip().rstrip(","),
                    sep=",", dtype=np.int64)
if len(LUT) != 1025:
    raise ValueError("Invalid quarter-wave table")
RATE = 48000
CARRIERS = (174, 285, 396, 417, 528, 639, 741, 852, 963)
OFFSETS = (4000000000, 7830000000, 10100000000, 11110000000)


def seed_for(b):
    if len(b) not in (176, 5551) or b[:8] != b"QTST\x02\x00\x01\x01" or not any(b[144:176]):
        raise ValueError("Expected a sealed QTST v4 block envelope")
    root = H(b"QDEV_CB", NET, b[8:16], b[24:56], b[104:144])
    if b[176:]:
        root = H(b"QDEV_MERKLE", root, H(b"QDEV_TXID", NET, b[176:]))
    return H(b"QTST_WAVE_V4", NET, b[24:56], b[8:24], b[88:96], root)


def carrier(seed):
    """The tone in Hz: one the seed names (a genesis charter's), or one of the nine."""
    for hz in CARRIERS:
        if seed[:8] == b"TONE%04d" % hz:
            return hz
    return CARRIERS[int.from_bytes(seed[:8], "little") % 9]


def params(seed):
    l, r = struct.unpack("<II", seed[16:24])
    left = carrier(seed) * 10**9
    return (left, left + OFFSETS[0]), (l, r)


def pcm(seed, second):
    freq, phase = params(seed)
    def inc(f):
        return (f * 2**32 + RATE * 500000000) // (RATE * 10**9)
    n = np.arange(second * RATE, (second + 1) * RATE, dtype=np.int64)
    if second < 4 or second >= 296:
        sync = ((n % 1200) * 2**32) // 1200
        p = np.column_stack((sync, sync))
    else:
        t = n - 4 * RATE
        a = np.minimum(t, 73 * RATE)
        b = np.minimum(np.maximum(t - 73 * RATE, 0), 73 * RATE)
        c = np.maximum(t - 146 * RATE, 0)
        f = freq[0]
        alpha = OFFSETS[2 + (seed[24] & 1)]
        p = np.column_stack((phase[0] + t * inc(f),
                             phase[1] + a * inc(f + OFFSETS[0])
                             + b * inc(f + OFFSETS[1]) + c * inc(f + alpha))) & 0xffffffff
    x = p & 0x3fffffff
    x = np.where(p & 0x40000000, 2**30 - x, x)
    i = x >> 20
    v = LUT[i] + (((LUT[np.minimum(i + 1, 1024)] - LUT[i]) * (x & 0xfffff)) >> 20)
    signed = np.where(p & 0x80000000, -v, v)
    return ((signed * 24576) >> 15).astype("<i2").tobytes()


def audit(seed, wav, block=None):
    if wav.getparams()[:5] != (2, 2, RATE, 300 * RATE, "NONE"):
        raise ValueError("Expected five minutes of stereo PCM16 at 48 kHz")
    halves = []
    for part in range(2):
        h = hashlib.sha3_256()
        for second in range(150 * part, 150 * (part + 1)):
            data = wav.readframes(RATE)
            if data != pcm(seed, second):
                raise ValueError(f"PCM mismatch at second {second}")
            h.update(data)
        halves.append(h.digest())
        if block is not None and part == 0:
            if H(b"QTST_PART_A_V4", seed, halves[0], block[144:176]) != block[56:88]:
                raise ValueError("Part A header commitment mismatch")
    result = dict(seed=seed.hex(), frequencies_nHz=params(seed)[0],
                  part_a=halves[0].hex(), part_b=halves[1].hex())
    if block is not None:
        bid = H(b"WAVENOTE_TAPE_A_HDR_V2", block[:104])
        result.update(block_id=bid.hex(), fn1=H(b"FROSTNOTE_FN1", NET, bid, seed, *halves).hex())
    return result


def read_exact(sock, count):
    data = bytearray()
    while len(data) < count:
        chunk = sock.recv(count - len(data))
        if not chunk:
            raise ValueError("Truncated node reply")
        data.extend(chunk)
    return bytes(data)


def rpc(port, command, timeout=3):
    payload = command.encode("ascii")
    with socket.create_connection(("127.0.0.1", port), timeout=timeout) as sock:
        sock.sendall(b"QDEV" + struct.pack(">I", len(payload)) + payload)
        frame = read_exact(sock, 8)
        size = struct.unpack_from(">I", frame, 4)[0]
        if frame[:4] != b"QDEV" or not 0 < size <= 65536:
            raise ValueError("Invalid node reply framing")
        reply = read_exact(sock, size).decode("ascii")
    if reply.startswith("ERR "):
        raise ValueError("Node rejected the read request: " + reply[4:])
    return reply


def try_active_block(port, height, call=rpc):
    fields = call(port, "status").split()
    if len(fields) != 7 or fields[:2] != ["QTST", NET.hex()]:
        raise ValueError("Expected the matching QTST v4 node on loopback")
    count = int(fields[2])
    if not 0 <= height < count:
        raise ValueError("Block height is not present on the active chain")
    raw = call(port, f"get {height}")
    if len(raw) not in (352, 11102):
        raise ValueError("Wrong block length in node reply")
    block = bytes.fromhex(raw)
    seed_for(block)
    if int.from_bytes(block[8:16], "little") != height:
        raise ValueError("Node returned a different block height")
    return block


def audit_active(port, height, wav, expected=None, call=rpc):
    block = try_active_block(port, height, call)
    block_id = H(b"WAVENOTE_TAPE_A_HDR_V2", block[:104]).hex()
    if expected is not None and expected.lower() != block_id:
        raise ValueError("Requested block ID is not active at that height")
    result = audit(seed_for(block), wav, block)
    if try_active_block(port, height, call) != block:
        raise ValueError("Active block changed during verification; run again")
    result.update(
        chain_membership="reported_active_before_and_after_by_local_node",
        network_id=NET.hex(),
        height=height,
    )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--block", type=Path)
    source.add_argument("--seed", type=bytes.fromhex)
    source.add_argument("--node-port", type=int, help="QTST v4 loopback node")
    parser.add_argument("--height", type=int)
    parser.add_argument("--expected-block-id")
    parser.add_argument("wav")
    args = parser.parse_args()
    if args.node_port is not None:
        if not 1 <= args.node_port <= 65535 or args.height is None or args.height < 0:
            parser.error("--node-port requires a valid port and --height")
        if args.expected_block_id is not None:
            try:
                if len(args.expected_block_id) != 64 or len(bytes.fromhex(args.expected_block_id)) != 32:
                    raise ValueError
            except ValueError:
                parser.error("--expected-block-id must be 64 hexadecimal characters")
    elif args.height is not None or args.expected_block_id is not None:
        parser.error("--height and --expected-block-id require --node-port")
    try:
        with wave.open(args.wav, "rb") as wav:
            if args.node_port is not None:
                result = audit_active(args.node_port, args.height, wav, args.expected_block_id)
            else:
                block = args.block.read_bytes() if args.block else None
                seed = seed_for(block) if block is not None else args.seed
                if len(seed) != 32:
                    raise ValueError("Expected 32 bytes of seed")
                result = audit(seed, wav, block)
                result["chain_membership"] = "not_checked_offline"
        print(json.dumps(result, indent=2))
    except (OSError, ValueError, EOFError, wave.Error) as err:
        parser.exit(1, f"Soundform verification failed: {err}\n")


if __name__ == "__main__":
    main()
