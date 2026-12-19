"""Integration check using built qoin-node and icelynx binaries; no deployment."""

import argparse
from contextlib import contextmanager
import importlib.util
from pathlib import Path
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("rc_sync", HERE / "rc-sync.py")
rc = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rc)


@contextmanager
def node(bin_dir, directory, profile="QOIN-RC-EMPTY"):
    with subprocess.Popen([bin_dir / "qoin-node", directory, "0", profile],
                          stdout=subprocess.PIPE, text=True) as proc:
        try:
            ready = proc.stdout.readline().split()
            assert ready and ready[0] == "ready", ready
            yield int(ready[1].split(":")[-1])
        finally:
            proc.terminate()
            proc.wait(timeout=10)


def run(bin_dir, fixture):
    raw = bytes.fromhex(fixture.read_text())
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        with (node(bin_dir, root / "A") as a, node(bin_dir, root / "B") as b,
              node(bin_dir, root / "QTST", "QTST") as qtst):
            def cli(src, dst, file=fixture):
                return subprocess.run([sys.executable, HERE / "rc-sync.py", str(src), str(dst),
                                       "--fixture", file], capture_output=True, text=True, timeout=90)

            assert rc.status(b)[2] == "0"
            run = cli(a, b)
            assert run.returncode and "Source does not have" in run.stderr, run
            assert "accepted" in rc.rpc(a, "submit " + raw.hex())
            run = cli(a, qtst)
            assert run.returncode and "pinned QOIN-RC network" in run.stderr, run
            assert rc.rpc(qtst, "status").split()[2] == "0"
            altered = root / "wrong.hex"
            altered.write_text((raw[:-1] + bytes([raw[-1] ^ 1])).hex())
            run = cli(a, b, altered)
            assert run.returncode and "Wrong QOIN-RC rehearsal fixture" in run.stderr, run
            assert rc.status(b)[2] == "0"
            run = cli(a, b)
            assert run.returncode == 0, run
            status = rc.status(a)
            assert rc.status(b) == status
            assert cli(a, b).returncode == 0
            assert list((root / "B").rglob("receipts")) == []
        with node(bin_dir, root / "B") as b:
            assert rc.status(b) == status
            assert rc.rpc(b, "get 0") == raw.hex()
            subprocess.run([bin_dir / "icelynx", str(b), "0"], check=True, timeout=90)
    print("PASS: independent node stores, repeat relay, restart, and IceLynx replay; wrong network and altered fixture rejected")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin-dir", type=Path, default=Path("target/release"))
    parser.add_argument("--fixture", type=Path, default=HERE / "rc-genesis.hex")
    args = parser.parse_args()
    run(args.bin_dir.resolve(), args.fixture.resolve())
