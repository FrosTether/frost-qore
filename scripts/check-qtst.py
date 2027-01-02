"""Recompute QTST target and chainwork from stored headers using Python integers.
This does not verify signatures or RandomX. Run on exported block files.
"""
import hashlib
import sys
from pathlib import Path

network = hashlib.sha3_256(b"QOIN/QTST/v6/frostsync40/1337013370/1797465600/201fffff/300/172800/spend-window-3/sine-window-288").digest()
# Blocks live in chain.redb. Write them out first, with the node stopped:
#   qoin-node --export DATA_ROOT/QTST/NETWORK OUT && check-qtst.py OUT
folder = Path(sys.argv[1])
if not any(folder.glob("*.blk")):
    folder = folder / "QTST" / network.hex()
states = {network: (0, 0, 1797465600, 0)}
targets = set()
best = None
for path in sorted(folder.glob("*.blk")):
    raw = path.read_bytes()[:104]
    ident = hashlib.sha3_256(b"WAVENOTE_TAPE_A_HDR_V2" + raw).digest()
    height, first, prev, work = states[raw[24:56]]
    ts = int.from_bytes(raw[16:24], "little")
    if len(raw) != 104 or raw[:4] != b"QTST" or ts < prev + (300 if height else 0) or int.from_bytes(raw[8:16], "little") != height:
        raise ValueError(path)
    if path.name != f"{height:06}-{ident.hex()}.blk":
        raise ValueError(path)
    if height == 0:
        first = ts
    delta = prev - first - 300 * (height - 1) if height else 0
    power, f = divmod(delta * 65536 // 172800, 65536)
    scale = 65536 + ((195766423245049*f + 971821376*f**2 + 5127*f**3 + 2**47) >> 48)
    target = (0x1fffff << 232) * scale
    if power > 32:
        target = 1 << 256
    elif power < -256:
        target = 0
    else:
        target = (target << max(0, power-16)) >> max(0, 16-power)
    target = max(1 << 224, min(target, 0x7fffff << 232))
    size = (target.bit_length()+8)//8
    shift = 8*(size-3)
    bits = (size << 24) | (target >> shift)
    if int.from_bytes(raw[88:96], "little") != bits:
        raise ValueError(f"wrong difficulty {path}")
    targets.add(bits)
    work += (1 << 256) // (1 + ((target >> shift) << shift))
    states[ident] = (height+1, first, ts, work)
    best = min(best or (-work, ident), (-work, ident))
if not best:
    raise SystemExit("No QTST headers found")
print("PASS", len(states)-1, "headers,", len(targets), "distinct targets, chainwork", -best[0], "tip", best[1].hex())
