"""Relay the pinned QOIN-RC rehearsal block between explicit loopback endpoints.

Only QOIN-RC at height zero is supported. Production activation, mining,
wallets, and general block sync are out of scope.
"""

import argparse
import hashlib
from pathlib import Path
import socket
import struct


NETWORK = "909ad77603c2b2c42be20b092522b460be27abfc87fd05c691b16d9e023481ff"
FIXTURE_SHA256 = "f081ee06a68330e6f4f6756312978000fd03249e103be6c10a453b50093ec67f"
FRAME = struct.Struct(">4sI")


def rpc(port, command):
    payload = command.encode("ascii")
    with socket.create_connection(("127.0.0.1", port), timeout=20) as sock:
        sock.sendall(FRAME.pack(b"QDEV", len(payload)) + payload)
        with sock.makefile("rb") as reader:
            header = reader.read(FRAME.size)
            if len(header) != FRAME.size:
                raise ValueError("Truncated node reply")
            magic, length = FRAME.unpack(header)
            if magic != b"QDEV" or not 0 < length <= 65536:
                raise ValueError("Invalid node reply framing")
            reply = reader.read(length)
            if len(reply) != length:
                raise ValueError("Truncated node reply")
    text = reply.decode("ascii")
    if text.startswith("ERR "):
        raise ValueError(text[4:])
    return text


def status(port):
    fields = rpc(port, "status").split()
    if len(fields) != 7 or fields[:2] != ["QOIN-RC", NETWORK]:
        raise ValueError("Expected the pinned QOIN-RC network; no relay attempted")
    return fields


def relay(source, destination, fixture):
    if not all(1 <= port <= 65535 for port in (source, destination)) or source == destination:
        raise ValueError("Specify two distinct valid loopback ports")
    if hashlib.sha256(fixture).hexdigest() != FIXTURE_SHA256:
        raise ValueError("Wrong QOIN-RC rehearsal fixture")
    expected = fixture.hex()
    tip = hashlib.sha3_256(b"WAVENOTE_TAPE_A_HDR_V2" + fixture[:104]).hexdigest()
    src = status(source)
    dst = status(destination)
    if src[2:5] != ["1", tip, "13.37013370"] or rpc(source, "get 0") != expected:
        raise ValueError("Source does not have exactly the pinned rehearsal block")
    if dst[2:] == ["0", NETWORK, "0.00000000", "0", "0"]:
        # The destination's existing consensus code validates the full block,
        # pinned genesis and proof of work. No timing-receipt file is copied.
        rpc(destination, "submit " + expected)
    elif dst != src or rpc(destination, "get 0") != expected:
        raise ValueError("Destination is neither empty nor already at the source checkpoint")
    if status(source) != src or status(destination) != src:
        raise ValueError("Node state changed or did not converge")
    if rpc(destination, "get 0") != expected or rpc(destination, "tape 0") != rpc(source, "tape 0"):
        raise ValueError("Destination block or Tape B did not match")
    return tip


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=int, help="source loopback port")
    parser.add_argument("destination", type=int, help="destination loopback port")
    parser.add_argument("--fixture", type=Path, default=Path(__file__).with_name("rc-genesis.hex"))
    args = parser.parse_args()
    try:
        tip = relay(args.source, args.destination, bytes.fromhex(args.fixture.read_text()))
    except (OSError, ValueError) as error:
        parser.exit(1, f"QOIN-RC relay failed: {error}\n")
    print(f"QOIN-RC rehearsal block {tip} verified on both endpoints; no mainnet activation")


if __name__ == "__main__":
    main()
