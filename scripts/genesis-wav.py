"""Export the genesis WAV of a charter chain and check it without the Rust code.

    python3 scripts/genesis-wav.py PORT CHARTER OUTPUT.wav

Reads block 0 from a loopback GENESIS-TEST node, works out its wave seed from
the block and charter bytes alone, renders the five minutes, compares every
sample and checks the block's Part A commitment. No keys. Never overwrites.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import wave

from frostnote import H, audit, carrier, rpc

RULES = b"fair-launch-v6/split-65-20-10-5/payout-2-of-3/sine-window-288/frostsync40/genesis-tone-2/min-300-aim-330-half-3600/cap-33000000/recover-slh192"


def network(charter):
    return H(b"QOIN/GENESIS-TEST/1", len(RULES).to_bytes(8, "little"), RULES, charter)


def fields(charter):
    return dict(line.split("=", 1) for line in charter.decode().splitlines()[1:])


def genesis_seed(block, net, tone):
    """The first eight bytes name the charter's tone. Block 0 carries no shares, no verifier proofs and no payment."""
    if (len(block) != 179 or block[:8] != b"QGEN\x02\x00\x04\x01" or any(block[8:16])
            or block[24:56] != net or not any(block[144:176]) or block[176] or block[178]):
        raise ValueError("not a sealed genesis of this charter")
    root = H(b"QDEV_CB", net, block[8:16], block[24:56], block[104:144])
    root = H(b"QOIN/SHARED/1", root, block[176:177])
    root = H(b"QOIN/VERIFIED/1", root, block[178:179])
    root = H(b"QOIN/TONE/1", root, block[177:178])
    seed = H(b"QOIN_WAVE_V4", net, block[24:56], block[8:24], block[88:96], root)
    return b"TONE%04d" % tone + seed[8:]


def check(block, charter, path):
    net = network(charter)
    seed = genesis_seed(block, net, int(fields(charter)["tone"]))
    with wave.open(str(path), "rb") as wav:
        result = audit(seed, wav)
    if H(b"QOIN_PART_A_V4", seed, bytes.fromhex(result["part_a"]), block[144:176]) != block[56:88]:
        raise ValueError("the block does not commit to this WAV")
    tone, start = carrier(seed), fields(charter)["not-before"]
    if int.from_bytes(block[16:24], "little") < int(start):
        raise ValueError("the block is earlier than its charter allows")
    return dict(tone_hz=tone, network=net.hex(), genesis_block=H(b"WAVENOTE_TAPE_A_HDR_V2", block[:104]).hex(),
                wav_sha3_256=H(Path(path).read_bytes()).hex(), **result)


def main(port, charter_path, output, renderer=None):
    renderer = renderer or os.environ.get("QOIN_RENDERER", "target/release/qoin-tape-b")
    charter, output = Path(charter_path).read_bytes(), Path(output)
    status = rpc(int(port), "status").split()
    if status[:2] != ["GENESIS-TEST", network(charter).hex()]:
        raise ValueError("this node runs another chain or charter")
    block = bytes.fromhex(rpc(int(port), "get 0"))
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        path = Path(tmp) / "genesis.wav"
        seed = genesis_seed(block, network(charter), int(fields(charter)["tone"]))
        subprocess.run([renderer, seed.hex(), str(path)], check=True, stdout=subprocess.DEVNULL)
        result = check(block, charter, path)
        output.hardlink_to(path)
    return result


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    try:
        print(json.dumps(main(*sys.argv[1:]), indent=2))
    except (ValueError, OSError, EOFError, wave.Error, subprocess.SubprocessError) as exc:
        raise SystemExit(f"Genesis WAV check failed: {exc}") from exc
