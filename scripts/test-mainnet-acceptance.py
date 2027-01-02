#!/usr/bin/env python3
"""Run the mainnet acceptance checks on two clean local nodes. About three minutes.

    cargo build --release --locked --workspace
    cargo build --release --locked -p qoin-consensus --example acceptance-chain
    python3 scripts/test-mainnet-acceptance.py [REPORT.json]

Two nodes with separate empty stores each get the same blocks: a throwaway
charter chain with one signed payment, and blocks that each break one rule.
Both must refuse every bad block for the right reason, agree on the result and
come back identical after a restart. Two launch blockers are then measured:
whether the pinned QOIN genesis opens, and what replacing a young chain costs.

Exit 1: a check failed. Exit 2: the checks passed, but mainnet is still
blocked. Exit 0: neither. Nothing here has value or leaves this computer.
"""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import socket
import subprocess as sp
import sys
import tempfile
import time

from functools import partial

import frostnote

BIN = Path(os.environ.get("QOIN_BIN", "target/release")).resolve()
REFUSALS = {
    "subsidy-one-atom-over": "coinbase mismatch",
    "subsidy-one-atom-under": "coinbase mismatch",
    "less-than-300-seconds": "network requires 300 seconds between rewards",
    "retired-signature-suite": "header or Merkle mismatch",
    "easier-difficulty": "header or Merkle mismatch",
    "unknown-tone": "",
    "proof-of-work": "invalid RandomX proof",
    "other-network": "unknown parent",
    "immature-coin": "immature",
    "broken-signature": "invalid signature",
    "amount-changed-after-signing": "invalid signature",
    "signed-by-someone-else": "owner mismatch",
    "signed-for-other-network": "invalid signature",
    "overspend": "overspend",
    "double-spend": "missing or spent input",
}


# A node's first block sets up RandomX, which takes a small computer several seconds.
rpc = partial(frostnote.rpc, timeout=60)


def node(store, network, **env):
    return sp.Popen([BIN / "qoin-node", store, "0", network], stdout=sp.PIPE, stderr=sp.PIPE, text=True,
                    env={**os.environ, **env})


def ready(p):
    for line in p.stdout:
        if line.startswith("ready "):
            return int(line.split()[1].split(":")[1])
    raise RuntimeError(p.stderr.read().strip())


def stop(p):
    p.terminate()
    p.communicate()


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def view(port, payee):
    """Everything two nodes must agree on."""
    height = int(rpc(port, "status").split()[2])
    return [rpc(port, q) for q in ("status", f"coins {payee}", f"balance {payee}", "reserves", "payouts",
                                   "get 0", f"get {height - 1}", f"tape {height - 1}")]


def refused(port, block):
    try:
        return None if rpc(port, "submit " + block) else ""
    except ValueError as e:
        return str(e).removeprefix("Node rejected the read request: ")


def candidate(tmp):
    """Open QOIN mainnet on two clean stores."""
    answers = []
    for store in "XY":
        p = node(tmp / store, "QOIN-RC")
        try:
            answers.append("opened: " + rpc(ready(p), "status"))
        except RuntimeError as e:
            answers.append("refused: " + str(e))
        finally:
            stop(p)
    return answers


def main():
    out, failed, blockers = {}, [], []

    def check(name, ok, detail=""):
        out[name] = {"ok": bool(ok), "detail": detail}
        print("PASS" if ok else "FAIL", name, detail, flush=True)
        if not ok:
            failed.append(name)

    with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(2) as pool:
        tmp, procs = Path(tmp), []
        both = pool.map
        charter = tmp / "charter.txt"
        charter.write_text("QOIN TEST GENESIS CHARTER 2\nname=acceptance\ntone=528\n"
                           f"not-before={int(time.time()) - 30_000}\ndedication=6214f1318d1aa0656cfbf519369f8a6f5331d223b605bbde3e44ad445d1c7e62\nimprint={'07' * 32}\ninvite-threshold=0\n")
        env = dict(QOIN_CHARTER=str(charter))
        public = f"127.0.0.1:{free_port()}"
        try:
            a, b = node(tmp / "A", "GENESIS-TEST", QOIN_PUBLIC_ADDR=public, **env), node(tmp / "B", "GENESIS-TEST", **env)
            procs += [a, b]
            ports = [ready(a), ready(b)]
            empty = [rpc(p, "status") for p in ports]
            check("both nodes start empty on the same network id", empty[0] == empty[1] and empty[0].split()[2] == "0",
                  empty[0].split()[1])

            miner = sp.Popen([BIN / "examples/acceptance-chain"], stdout=sp.PIPE, stderr=sp.PIPE, text=True,
                             env={**os.environ, **env})
            procs.append(miner)
            rival, accepted, seen = [], True, set()
            for line in miner.stdout:
                label, _, block = line.split()
                if label == "main":
                    accepted &= all(both(lambda p: rpc(p, "submit " + block).startswith("accepted"), ports))
                elif label == "rival":
                    rival.append(block)
                else:
                    label = label.removeprefix("bad:")
                    before = [rpc(p, "status") for p in ports]
                    why = list(both(lambda p: refused(p, block), ports))
                    same = [rpc(p, "status") for p in ports] == before
                    seen.add(label)
                    check("refuse " + label, same and why[0] == why[1] and why[0] and REFUSALS[label] in why[0], str(why[0]))
            facts = dict(f.split("=") for f in miner.communicate()[1].split())
            check("every bad block was tried", miner.returncode == 0 and seen == set(REFUSALS))
            payee = facts["payee"]
            first = [view(p, payee) for p in ports]
            check("both nodes accept the good chain and agree", accepted and first[0] == first[1], first[0][0])
            check("the signed payment arrived once", first[0][2] == "available=1.00000000 immature=0.00000000", first[0][2])

            stop(a), stop(b)
            a = node(tmp / "A", "GENESIS-TEST", QOIN_PUBLIC_ADDR=public, **env)
            b = node(tmp / "B", "GENESIS-TEST", QOIN_PEERS=public, **env)
            procs += [a, b]
            ports = [ready(a), ready(b)]
            check("both nodes are identical after a restart", [view(p, payee) for p in ports] == first)

            # Launch blocker 1: replace blocks on a chain that is hours old. Node A is
            # handed the new branch; node B follows A over its public port.
            for block in rival:
                rpc(ports[0], "submit " + block)
            after = view(ports[0], payee)
            end = time.monotonic() + 90
            while rpc(ports[1], "status").split()[3] != after[0].split()[3] and time.monotonic() < end:
                time.sleep(1)
            check("both nodes agree on competing branches", view(ports[1], payee) == after)
            # The good chain keeps to 330 s, which holds difficulty at 8 hashes. The branch comes at 300 s.
            check("difficulty rises when blocks come at the minimum gap",
                  int(facts["main-work"]) <= 8 * int(facts["main"]) and int(facts["rival-work"]) > 8 * int(facts["rival"]),
                  f"main {facts['main-work']}/{facts['main']}, branch {facts['rival-work']}/{facts['rival']}")
            if after[2] != first[0][2]:
                blockers.append(f"A new chain is cheap to rewrite until difficulty catches up with its miners: "
                                f"{facts['rival-hashes']} RandomX hashes on one CPU core undid a payment and "
                                f"{int(facts['main']) - 2} blocks. Mainnet now starts at about 262,000 hashes a block (this test chain starts at 8).")
        finally:
            for p in procs:
                if p.poll() is None:
                    stop(p)
        # Launch blocker 2: QOIN mainnet has no genesis pinned yet. Both stores
        # must open empty, at height 0, on the same network id.
        answers = candidate(tmp)
        out["QOIN mainnet store"] = answers
        if not all(x.startswith("opened") for x in answers) or answers[0] != answers[1]:
            blockers.append("QOIN mainnet does not open an empty store: " + answers[0])
        else:
            blockers.append("No QOIN mainnet genesis is pinned yet. Make one only after review.")

    for line in blockers:
        print("BLOCKER", line)
    if len(sys.argv) > 1:
        Path(sys.argv[1]).write_text(json.dumps({"checks": out, "failed": failed, "blockers": blockers, "facts": facts}, indent=2) + "\n")
    return 1 if failed else 2 if blockers else 0


if __name__ == "__main__":
    sys.exit(main())
