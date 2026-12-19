"""Run two independent processes with separate fresh stores, then replay each."""
from pathlib import Path
import hashlib
import os
import socket
import subprocess as sp
import tempfile
import secrets

bin_dir = Path("target/release")
node = bin_dir / "qoin-node"
wallet = bin_dir / "qoinlocker"
net = "909ad77603c2b2c42be20b092522b460be27abfc87fd05c691b16d9e023481ff"
raw = bytes.fromhex(Path("scripts/rc-genesis.hex").read_text())
block_id = hashlib.sha3_256(b"WAVENOTE_TAPE_A_HDR_V2" + raw[:104]).hexdigest()
assert raw[:4] == b"QOIN" and raw[24:56].hex() == net
assert int.from_bytes(raw[136:144], "little") == 1337013370
pw = secrets.token_hex(24)


def call(*args, password=pw, reject=False):
    p = sp.run([wallet, *args], input=password+"\n", text=True, capture_output=True,
               env=dict(os.environ, QDEV_PASSWORD_PIPE="1"))
    assert (p.returncode != 0) == reject, (args[0], p.stderr)
    return p.stderr if reject else p.stdout.strip()


def rpc(port, cmd, reject=False):
    b = cmd.encode()
    with socket.create_connection(("127.0.0.1", port), 20) as s:
        s.sendall(b"QDEV" + len(b).to_bytes(4,"big") + b)
        with s.makefile("rb") as reader:
            assert reader.read(4) == b"QDEV"
            reply = reader.read(int.from_bytes(reader.read(4),"big")).decode()
    assert reply.startswith("ERR ") == reject, reply
    return reply


with tempfile.TemporaryDirectory() as tmp:
    folder = Path(tmp)
    src, dst, bad, sig = [folder / s for s in ("backup.qme", "imported", "bad", "sig")]
    owner = call("rc-new", src)
    assert len(owner) == 64 and call("rc-preview", src) == owner
    assert call("rc-import", src, owner, dst) == owner
    call("rc-import", src, owner, dst, reject=True)
    assert src.read_bytes() == dst.read_bytes()
    call("rc-preview", src, password=pw+"wrong", reject=True)
    for i in (8,40,100,-1):
        data = bytearray(src.read_bytes())
        data[i] ^= 1
        bad.write_bytes(data)
        call("rc-preview", bad, reject=True)
    for tag in (b"FMPROT01",b"QDEVSK01",b"QTSTBK01",b"QMEQNA02",b"wallet.dat",b"keys.esc"):
        bad.write_bytes(tag + bytes(168))
        error = call("rc-preview", bad, reject=True)
        if tag == b"FMPROT01":
            assert "prototype" in error
    call("rc-sign",dst,block_id,"11"*32,"22"*32,"123","1",sig)
    print("Wallet round-trip, overwrite, password, network, suite, corruption and legacy cases passed")
    expected = None
    for store in ("A", "B"):
        for restart in (False,True):
            proc = sp.Popen([node,folder/store,"0","QOIN-RC-EMPTY"], stdout=sp.PIPE,text=True)
            try:
                hello = proc.stdout.readline().split()
                port = int(hello[1].split(":")[1])
                assert hello[2:4] == ["QOIN-RC",net]
                if not restart:
                    assert hello[4] == "0"
                    for pos in (0,24,136,96):
                        wrong = bytearray(raw)
                        wrong[pos] ^= 1
                        error = rpc(port,"submit "+wrong.hex(),True)
                        if pos == 136:
                            assert "coinbase mismatch" in error
                        print(store, pos, error)
                    assert rpc(port,"status").split()[2]=="0"
                    assert "accepted" in rpc(port,"submit "+raw.hex())
                assert rpc(port,"get 0") == raw.hex()
                state = (rpc(port,"status"),rpc(port,"coins "+raw[104:136].hex()),rpc(port,"tape 0"))
                assert state[0].split()[2:5] == ["1",block_id,"13.37013370"]
                assert state[1].endswith(" 1337013370 60")
                if expected is None:
                    expected = state
                assert expected == state
                cmd = "check-signature "+owner+" "
                assert "signature valid" in rpc(port,cmd+sig.read_bytes().hex())
                wrong = bytearray(sig.read_bytes())
                wrong[-1] ^= 1
                rpc(port,cmd+wrong.hex(),True)
                sp.run([bin_dir/"icelynx",str(port),"0"],check=True,stdout=sp.DEVNULL)
                print(store,"replay" if restart else "fresh",*state)
            finally:
                proc.terminate()
                proc.wait()
    print("PASS: matching state, maturity, node signature checks, independent IceLynx verification")
