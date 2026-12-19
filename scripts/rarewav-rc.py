"""RareForm relay and RareWav internal QOIN-RC check. Requires two independent loopback nodes.

Run from a source checkout with numpy and a built qoin-tape-b:
python3 scripts/rarewav-rc.py PORT_A PORT_B HEIGHT OUTPUT.wav
Only a shared active post-fixture block can be exported. No keys or signing.
"""
import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import wave

from frostnote import H, audit, rpc


NET = bytes.fromhex("909ad77603c2b2c42be20b092522b460be27abfc87fd05c691b16d9e023481ff")
GENESIS = bytes.fromhex("c849a6dd9c29fbc4f485dc881e9c286544bd2c33e6b0242b863703d37522911a")


def block_id(block):
    return H(b"WAVENOTE_TAPE_A_HDR_V2", block[:104])


def active(port, height):
    state = rpc(port, "status").split()
    if len(state) != 7 or state[:2] != ["QOIN-RC", NET.hex()]:
        raise ValueError("Expected QOIN-RC")
    if not 1 <= height < int(state[2]) <= 512:
        raise ValueError("Expected a post-fixture height on the active chain")
    if block_id(bytes.fromhex(rpc(port, "get 0"))) != GENESIS:
        raise ValueError("Unexpected rehearsal genesis")
    block = bytes.fromhex(rpc(port, f"get {height}"))
    if (len(block) not in (176, 5551) or block[:8] != b"QOIN\x02\x00\x01\x01"
            or int.from_bytes(block[8:16], "little") != height or not any(block[144:176])):
        raise ValueError("Invalid sealed QOIN-RC block")
    if block_id(bytes.fromhex(rpc(port, f"get {height - 1}"))) != block[24:56]:
        raise ValueError("Wrong parent")
    return block


def seed_for(block):
    root = H(b"QDEV_CB", NET, block[8:16], block[24:56], block[104:144])
    if block[176:]:
        root = H(b"QDEV_MERKLE", root, H(b"QDEV_TXID", NET, block[176:]))
    return H(b"QOIN_WAVE_V4", NET, block[24:56], block[8:24], block[88:96], root)


def verify(block, path):
    seed = seed_for(block)
    with wave.open(str(path), "rb") as wav:
        result = audit(seed, wav)
    first, second = (bytes.fromhex(result[k]) for k in ("part_a", "part_b"))
    if H(b"QOIN_PART_A_V4", seed, first, block[144:176]) != block[56:88]:
        raise ValueError("Part A commitment mismatch")
    bid = block_id(block)
    result.update(block_id=bid.hex(), network=NET.hex(),
                  fn1=H(b"FROSTNOTE_FN1", NET, bid, seed, first, second).hex())
    return result


def verify_chain(binary, port):
    status = subprocess.check_output([binary, str(port)], text=True, timeout=180).split()
    if len(status) != 7 or status[:2] != ["QOIN-RC", NET.hex()]:
        raise ValueError("Expected verified QOIN-RC status")
    return status


def relay_one(args, block):
    """Explicitly relay one verified successor. No genesis, forks or rewards."""
    if args.expected_block_id is None:
        raise ValueError("Relay requires --expected-block-id")
    source = verify_chain(args.verifier, args.source)
    peer = verify_chain(args.verifier, args.peer)
    if int(source[2]) != args.height + 1 or source[3] != block_id(block).hex():
        raise ValueError("Expected the verified source tip")
    if int(peer[2]) != args.height or peer[3] != block[24:56].hex():
        raise ValueError("Peer must be exactly one block behind on the same chain")
    reply = rpc(args.peer, "submit " + block.hex())
    if not reply.startswith("accepted "):
        raise ValueError("Unexpected submission reply. Check peer status before retry")
    if verify_chain(args.verifier, args.peer)[:6] != source[:6]:
        raise ValueError("Post-relay state mismatch")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=int)
    parser.add_argument("peer", type=int)
    parser.add_argument("height", type=int)
    parser.add_argument("output", type=Path)
    parser.add_argument("--expected-block-id", help="Pin a known block ID")
    parser.add_argument("--verify-only", action="store_true", help="Audit an existing WAV")
    parser.add_argument("--relay-one", action="store_true", help="Submit one pinned tip to the peer before audio verification")
    parser.add_argument("--verifier", default="target/release/icelynx")
    parser.add_argument("--renderer", default="target/release/qoin-tape-b")
    args = parser.parse_args()
    ports = (args.source, args.peer)
    if args.source == args.peer or not all(0 < p < 65536 for p in ports):
        parser.error("Specify distinct loopback ports")
    block = active(args.source, args.height)
    if args.expected_block_id is not None and block_id(block).hex() != args.expected_block_id.lower():
        raise ValueError("Different active block ID")
    if args.relay_one:
        relay_one(args, block)
    if active(args.peer, args.height) != block:
        raise ValueError("Nodes disagree")

    def checked(path):
        result = verify(block, path)
        if any(active(p, args.height) != block for p in ports):
            raise ValueError("Active block changed during verification")
        return result

    if args.verify_only:
        result = checked(args.output)
    else:
        with tempfile.TemporaryDirectory(dir=args.output.parent) as directory:
            path = Path(directory) / "track.wav"
            subprocess.run([args.renderer, seed_for(block).hex(), str(path), "300"],
                           check=True, timeout=90, stdout=subprocess.DEVNULL)
            result = checked(path)
            args.output.hardlink_to(path)  # atomic, never overwrite existing audio
    print(json.dumps(dict(result, height=args.height, local_nodes_checked=2), indent=2))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, EOFError, wave.Error, subprocess.SubprocessError) as exc:
        raise SystemExit(f"RareWav verification failed: {exc}") from exc
