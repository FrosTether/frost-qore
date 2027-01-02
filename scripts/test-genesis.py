"""Make a throwaway genesis on a private chain, end to end. About 21 minutes.

    python3 scripts/test-genesis.py [KEEP_FOLDER] [HZ]

Two nodes, throwaway keys and random passwords. The five minutes per block are
part of the rules, so they can't be shortened. KEEP_FOLDER keeps the public
results (charter, block, WAV, report); keys are always deleted.
"""
import importlib.util
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess as sp
import sys
import tempfile
import time

from frostnote import rpc

BIN = Path(os.environ.get("QOIN_BIN", "target/release")).resolve()
spec = importlib.util.spec_from_file_location("genesis_wav", Path(__file__).with_name("genesis-wav.py"))
gw = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gw)
PASS = secrets.token_hex(24)


def run(tool, *args, fail=False, **env):
    p = sp.run([BIN / tool, *map(str, args)], input=PASS + "\n", text=True, capture_output=True,
               env={**os.environ, "QDEV_PASSWORD_PIPE": "1", **env})
    assert (p.returncode != 0) == fail, (tool, args[0], p.stdout, p.stderr)
    return p.stderr.strip() if fail else p.stdout.strip()


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def node(store, charter, **env):
    proc = sp.Popen([BIN / "qoin-node", store, "0", "GENESIS-TEST"], stdout=sp.PIPE, text=True,
                    env={**os.environ, "QOIN_CHARTER": str(charter), **env})
    assert proc.stdout.readline().startswith("charter ")
    hello = proc.stdout.readline().split()
    assert hello[0] == "ready", hello
    return proc, int(hello[1].split(":")[1])


def wait(what, seconds, check):
    end = time.monotonic() + seconds
    while not check():
        assert time.monotonic() < end, f"timed out: {what}"
        time.sleep(1)


def main():
    keep = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else None
    hz = sys.argv[2] if len(sys.argv) > 2 else "528"
    with tempfile.TemporaryDirectory() as tmp:
        tmp, procs = Path(tmp), []
        try:
            miner = run("qoinlocker", "new", tmp / "miner.qme")
            keys = [run("qoinlocker", "new", tmp / f"invite{i}.qme") for i in range(3)]
            payers = [run("qoinlocker", "new", tmp / f"payout{i}.qme") for i in range(3)]
            trainer = run("qoinlocker", "new", tmp / "trainer.qme")
            charter = tmp / "charter.txt"
            imprint = run("qoin-genesis", "imprint", "tone", 528, tmp / "imprint").removeprefix("imprint=")
            assert run("qoin-genesis", "check-imprint", imprint, tmp / "imprint") == "tone 528Hz"
            assert "quaron" in run("qoin-genesis", "imprint", "tone", 432, tmp / "no", fail=True)
            net = run("qoin-genesis", "charter", charter, "throwaway-test", hz, int(time.time()), imprint, 2, *keys, "--payout", *payers).split()[0][8:]
            other = tmp / "other.txt"
            run("qoin-genesis", "charter", other, "throwaway-test", hz, int(time.time()), imprint, 1, *keys)
            assert gw.network(charter.read_bytes()).hex() == net
            env = dict(QOIN_CHARTER=str(charter), QOIN_TONE="528")
            public = free_port()
            a, port = node(tmp / "A", charter, QOIN_PUBLIC_ADDR=f"127.0.0.1:{public}")
            procs.append(a)
            print("network", net, flush=True)
            print(run("frostweaver", port, miner, 1, **env).splitlines()[-1], flush=True)

            out = (keep or tmp) / "genesis-test.wav"
            out.parent.mkdir(parents=True, exist_ok=True)
            report = gw.main(port, charter, out, str(BIN / "qoin-tape-b"))
            assert report["tone_hz"] == int(hz)
            print(json.dumps(report, indent=2), flush=True)
            block0 = rpc(port, "get 0")

            # A second node takes the genesis over the network; one with another charter refuses it.
            b, port_b = node(tmp / "B", charter, QOIN_PEERS=f"127.0.0.1:{public}")
            c, port_c = node(tmp / "C", other)
            procs += [b, c]
            wait("peer sync", 60, lambda: rpc(port_b, "status").split()[2] == "1")
            assert rpc(port_b, "status") == rpc(port, "status")
            try:
                rpc(port_c, "submit " + block0)
                raise AssertionError("a different charter accepted this genesis")
            except ValueError as e:
                print("other charter:", e, flush=True)
            try:
                rpc(port, "submit " + block0)
                raise AssertionError("duplicate accepted")
            except ValueError:
                pass

            # The chain goes on from it with the first payout approval, and an outside check replays everything.
            def approve(wallet, n, fail=False):
                out = tmp / f"approval{n}"
                run("qoinlocker", "approve-payout", port, tmp / f"{wallet}.qme", "training", trainer, 100_000_000, out)
                return out

            try:
                rpc(port, f"template {miner} {approve('miner', 'x').read_bytes().hex()} 528")
                raise AssertionError("an outsider approved a payout")
            except ValueError as e:
                print("outsider:", e, flush=True)
            print(run("frostweaver", port, miner, 1, approve("payout0", 0), **env).splitlines()[-1], flush=True)
            wait("peer sync 2", 60, lambda: rpc(port_b, "status") == rpc(port, "status"))
            seen = run("icelynx", port_b, **env)
            assert "Verified 2 blocks on GENESIS-TEST" in seen
            before = rpc(port, "status")
            a.terminate()
            a.wait()
            a, port = node(tmp / "A", charter, QOIN_PUBLIC_ADDR=f"127.0.0.1:{public}")
            procs.append(a)
            assert rpc(port, "status") == before and rpc(port, "get 0") == block0
            assert (tmp / "A/GENESIS-TEST" / net / "chain.redb").is_file()

            # A later invite-only fork: two of the three genesis keys let someone in.
            fork = run("qoin-genesis", "fork", charter, 2, before.split()[3])
            run("qoin-genesis", "invite", fork, miner, 741, 1000, tmp / "i0")
            assert "not enough" in run("qoin-genesis", "check", charter, fork, tmp / "i0", 2, fail=True)
            run("qoin-genesis", "sign", fork, tmp / "i0", tmp / "invite0.qme", tmp / "i1")
            assert "not enough" in run("qoin-genesis", "check", charter, fork, tmp / "i1", 2, fail=True)
            run("qoin-genesis", "sign", fork, tmp / "i1", tmp / "invite2.qme", tmp / "i2")
            print(run("qoin-genesis", "check", charter, fork, tmp / "i2", 2))

            # One approval pays nothing. The second pays, and both nodes agree.
            assert rpc(port, "payouts").count("approval training") == 1
            assert rpc(port, f"balance {trainer}") == "available=0.00000000 immature=0.00000000"
            print(run("frostweaver", port, miner, 1, approve("payout2", 1), **env).splitlines()[-1], flush=True)
            assert rpc(port, f"balance {trainer}") == "available=0.00000000 immature=1.00000000"
            wait("peer sync 3", 90, lambda: rpc(port_b, "status") == rpc(port, "status"))
            print(rpc(port_b, "payouts"), flush=True)
            assert rpc(port_b, "payouts") == rpc(port, "payouts")
            assert rpc(port, "reserves") == "training=3.01104011 audit=2.00552004"
            if keep:
                shutil.copy(charter, keep / "charter-test.txt")
                (keep / "genesis-test-block.hex").write_text(block0 + "\n")
                (keep / "genesis-test-report.json").write_text(json.dumps(report, indent=2) + "\n")
            print("PASS")
        finally:
            for p in procs:
                p.terminate()
                p.wait()


if __name__ == "__main__":
    main()
