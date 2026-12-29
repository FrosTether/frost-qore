#!/usr/bin/env python3
"""Internal two-node, zero-value OM-REHEARSAL regression. No remote endpoints.

The copied block is a test vector generated and verified by the existing
State::template/Block::seal/Worker::valid/State::verify implementation on
OM-REHEARSAL, NOT the production candidate genesis. No mining or wallet keys
are used by this test. Every process, identity and data root is disposable.
"""
import hashlib
import os
from pathlib import Path
import queue
import re
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

NET = "51f0fe8daeb58d7b664a95bb287f79a7e9476bb2d11a80ac19f491773a4809ed"
TIP = "6c02020e97efaae8b123c4d9f83e5ed80ad1d17e2bd6b406755c935645a8c0da"
BLOCK = bytes.fromhex(
    "514f4d520200040100000000000000000026236b0000000051f0fe8daeb58d7b664a95bb287f79a7e9476bb2d11a80ac19f491773a4809edf973a6b95e346972cf1bb1e1cfb582ce9af1e2bf2bc22fca671d718765e28962ffff1f200000000001000000000000000101010101010101010101010101010101010101010101010101010101010101ed83c8ba000000000b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b000400"
)
# Additional independently verified zero-value fork fixtures for the process
# reorg regression. Both branches share BLOCK; no genesis is injected.
HARD_BRANCH = tuple(bytes.fromhex(x) for x in (
    "514f4d520200040101000000000000002c27236b000000006c02020e97efaae8b123c4d9f83e5ed80ad1d17e2bd6b406755c935645a8c0da37a7fcf5b25fe0a00e5420dc6e2005e6fd2150b4cdabbc7f8baa6b5c4ca5aaf0ffff1f200000000002000000000000000202020202020202020202020202020202020202020202020202020202020202b175c8ba000000000b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b000400",
    "514f4d520200040102000000000000005828236b00000000018d2b4c61ed2c704d245b0a935a376159cf9588db18d9815aa6899ff5840a18d7f4c17cea2346ebbf63188b83bf2d03592e5b7bb2ec2db6ba6ba3311f89c0e6ffff1f20000000000e0000000000000002020202020202020202020202020202020202020202020202020202020202027567c8ba000000000b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b000400",
))
SOFT_BRANCH = tuple(bytes.fromhex(x) for x in (
    "514f4d520200040101000000000000002c6d286b000000006c02020e97efaae8b123c4d9f83e5ed80ad1d17e2bd6b406755c935645a8c0da5826570524013b79edfa1ba098830c038bf1e21a1c0546780eb9e2d4b4ca5887ffff1f200000000007000000000000000303030303030303030303030303030303030303030303030303030303030303b175c8ba000000000b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b000400",
    "514f4d52020004010200000000000000586e286b000000002a9e6f401f9a43618edc723b58695777f5f01f3bcc8f30c5e448a5f4ebc6301f15b882e8fa619469d80793de174ec26875da71a9570914bc45996a0f03543a04fcff7f2000000000000000000000000003030303030303030303030303030303030303030303030303030303030303037567c8ba000000000b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b000400",
    "514f4d52020004010300000000000000846f286b00000000a37a2b08ca2821d20f9cc069101a9308f124b0eb1db73c9c6d16984d178d2eb78129514b8fcb717ac628e8099bd009623f328774a837d6d12d351803506cc57afcff7f2000000000000000000000000003030303030303030303030303030303030303030303030303030303030303033959c8ba000000000b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b000400",
))
EXPECTED = f"OM-REHEARSAL {NET} 1 {TIP} 31.33703149 8 1"
EMPTY = f"OM-REHEARSAL {NET} 0 {NET} 0.00000000 0 0"
# Keep test child processes isolated from user credentials and chain settings.
ENV = {'PATH': os.defpath}


def recv_exact(s, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = s.recv(n-len(buf))
        if not chunk:
            raise RuntimeError("short reply")
        buf.extend(chunk)
    return bytes(buf)


def status(port):
    with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
        s.sendall(b"QDEV"+struct.pack(">I",6)+b"status")
        magic, n = struct.unpack(">4sI", recv_exact(s,8))
        assert magic == b"QDEV" and 0 < n <= 65536
        return recv_exact(s,n).decode()


class Proc:
    def __init__(self, args, env=None):
        self.p = subprocess.Popen([str(a) for a in args], env=ENV if env is None else env,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  text=True, bufsize=1)
        self.q=queue.Queue()
        self.lines=[]
        def drain():
            for line in self.p.stdout:
                self.lines.append(line.rstrip())
                self.q.put(line.rstrip())
        self.t=threading.Thread(target=drain,daemon=True)
        self.t.start()

    def match(self, pattern, timeout=60):
        end=time.monotonic()+timeout
        while time.monotonic()<end:
            try: line=self.q.get(timeout=max(.01,end-time.monotonic()))
            except queue.Empty: break
            m=re.search(pattern,line)
            if m: return m
        raise RuntimeError(f"missing process output {pattern}: {self.lines[-12:]}")

    def stop(self):
        if self.p.poll() is None:
            self.p.terminate()
            try: self.p.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.p.kill(); self.p.wait()
        self.t.join(timeout=5)
        self.p.stdout.close()


def main():
    bindir=Path(sys.argv[1] if len(sys.argv)>1 else "target/release").resolve()
    node, gate = bindir/"qoin-node", bindir/"fotrgate"
    assert node.is_file() and gate.is_file()
    assert hashlib.sha3_256(b"WAVENOTE_TAPE_A_HDR_V2"+BLOCK[:104]).hexdigest()==TIP
    procs=[]
    with tempfile.TemporaryDirectory(prefix="qoin-auth-rehearsal-") as tmp:
        d=Path(tmp)
        def ident(name):
            path=d/(name+".key")
            out=subprocess.run([gate,"--init-rehearsal-identity",path],env=ENV,
                               check=True,capture_output=True,text=True,timeout=20).stdout
            pin=re.search(r"fingerprint=([a-f0-9]{32})",out).group(1)
            assert path.stat().st_mode & 0o077 == 0
            return path,pin
        def start_node(root, network="OM-REHEARSAL", **extra):
            p=Proc([node,root,"0",network], dict(ENV,**extra))
            procs.append(p)
            ready=p.match(r"^ready 127\.0\.0\.1:(\d+) (.+)$")
            return p,int(ready.group(1)),ready.group(2)
        def audit_copy(store, expected):
            before={p.name:p.read_bytes() for p in store.glob("*.blk")}
            r=subprocess.run([node,"--audit-store",store,"OM-REHEARSAL"],
                             env=ENV,capture_output=True,text=True,timeout=60)
            assert r.returncode==0 and r.stdout.strip().endswith(expected), r.stderr
            assert {p.name:p.read_bytes() for p in store.glob("*.blk")}==before

        def put_branch(root, branch):
            store=root/"OM-REHEARSAL"/NET
            store.mkdir(parents=True)
            for raw in (BLOCK,*branch):
                height=int.from_bytes(raw[8:16],"little")
                bid=hashlib.sha3_256(b"WAVENOTE_TAPE_A_HDR_V2"+raw[:104]).hexdigest()
                (store/f"{height:06}-{bid}.blk").write_bytes(raw)
            return store
        try:
            aid,apin=ident("A"); bid,bpin=ident("B"); cid,_=ident("C")
            adir=d/"A"/"OM-REHEARSAL"/NET; adir.mkdir(parents=True)
            (adir/f"000000-{TIP}.blk").write_bytes(BLOCK)
            a,a_port,a_initial=start_node(d/"A", QOIN_REHEARSAL_IDENTITY=str(aid))
            assert a_initial==EXPECTED and status(a_port)==EXPECTED
            g=Proc([gate,"--rehearsal",aid,"127.0.0.1:0",str(a_port),bpin])
            procs.append(g)
            m=g.match(r"^rehearsal read-only gateway on 127\.0\.0\.1:(\d+) pin=([a-f0-9]{32})$")
            gateport=int(m.group(1)); assert m.group(2)==apin
            peer=f"fotr://127.0.0.1:{gateport}#{apin}"
            b,b_port,b_initial=start_node(d/"B", QOIN_REHEARSAL_IDENTITY=str(bid),QOIN_PEERS=peer)
            assert b_initial==EMPTY, b_initial
            deadline=time.monotonic()+60
            while status(b_port)!=EXPECTED:
                if time.monotonic()>deadline:
                    raise RuntimeError(f"authenticated follower did not validate copied block: {b.lines[-12:]}")
                time.sleep(.2)
            print("PASS two clean loopback nodes independently accepted identical OM-REHEARSAL status",flush=True)
            bp=d/"B"/"OM-REHEARSAL"/NET/f"000000-{TIP}.blk"
            assert bp.read_bytes()==BLOCK
            b.stop()
            audit_copy(bp.parent,EXPECTED)
            restarted,restart_port,restart_initial=start_node(d/"B")
            assert restart_initial==EXPECTED and status(restart_port)==EXPECTED
            print("PASS authenticated follower persisted exact block and recovered after restart",flush=True)
            c,c_port,c_initial=start_node(d/"C",QOIN_REHEARSAL_IDENTITY=str(cid),QOIN_PEERS=peer)
            assert c_initial==EMPTY
            c.match("rehearsal peer not allowlisted",timeout=25)
            assert status(c_port)==EMPTY
            print("PASS wrong client identity rejected; no block accepted",flush=True)
            wp="0"*32
            assert wp!=apin
            w,w_port,w_initial=start_node(d/"wrong-pin",QOIN_REHEARSAL_IDENTITY=str(bid),
                                          QOIN_PEERS=f"fotr://127.0.0.1:{gateport}#{wp}")
            assert w_initial==EMPTY
            w.match("server fingerprint does not match the pinned one",timeout=25)
            assert status(w_port)==EMPTY
            print("PASS wrong server pin rejected; no block accepted",flush=True)
            foreign,foreign_port,_=start_node(d/"foreign", network="42"*32)
            r=subprocess.run([gate,"--rehearsal",aid,"127.0.0.1:0",str(foreign_port),bpin],
                             env=ENV,capture_output=True,text=True,timeout=10)
            assert r.returncode!=0 and "different rehearsal upstream network" in r.stderr
            # Invalid opt-in configuration must fail before opening a data directory.
            invalid=d/"not-a-peer-store"
            r=subprocess.run([node,invalid,"0","QOIN-RC-EMPTY"],env=dict(ENV,QOIN_REHEARSAL_IDENTITY=str(bid),QOIN_PEERS=peer),
                             capture_output=True,text=True,timeout=10)
            assert r.returncode!=0 and not invalid.exists()
            invalid2=d/"not-a-public-store"
            r=subprocess.run([node,invalid2,"0","OM-REHEARSAL"],env=dict(ENV,QOIN_REHEARSAL_IDENTITY=str(bid),QOIN_PEERS=peer,QOIN_PUBLIC_ADDR="127.0.0.1:0"),
                             capture_output=True,text=True,timeout=10)
            assert r.returncode!=0 and not invalid2.exists()
            invalid3=d/"not-an-anonymous-store"
            r=subprocess.run([node,invalid3,"0","OM-REHEARSAL"],env=dict(ENV,QOIN_REHEARSAL_IDENTITY=str(bid),QOIN_PEERS="127.0.0.1:1"),
                             capture_output=True,text=True,timeout=10)
            assert r.returncode!=0 and not invalid3.exists()
            invalid4=d/"not-a-remote-store"
            r=subprocess.run([node,invalid4,"0","OM-REHEARSAL"],env=dict(ENV,QOIN_REHEARSAL_IDENTITY=str(bid),QOIN_PEERS=f"fotr://192.0.2.1:1#{apin}"),
                             capture_output=True,text=True,timeout=10)
            assert r.returncode!=0 and not invalid4.exists()
            r=subprocess.run([gate,"--rehearsal",aid,"192.0.2.1:0",str(a_port),bpin],
                             env=ENV,capture_output=True,text=True,timeout=10)
            assert r.returncode!=0 and "loopback-only" in r.stderr
            print("PASS wrong upstream network and production/public/anonymous/remote configuration rejected before use",flush=True)
            # Shut down all prior processes before the separate branch test,
            # avoiding simultaneous RandomX caches on small verification hosts.
            for p in reversed(procs): p.stop()
            procs.clear()
            put_branch(d/"harder",HARD_BRANCH)
            softer_store=put_branch(d/"softer",SOFT_BRANCH)
            hard,hard_port,hard_status=start_node(d/"harder",QOIN_REHEARSAL_IDENTITY=str(aid))
            av=hard_status.split(); assert av[2]=="3" and av[5]=="24" and av[6]=="3"
            g=Proc([gate,"--rehearsal",aid,"127.0.0.1:0",hard_port,bpin]);procs.append(g)
            match=g.match(r"^rehearsal read-only gateway on 127\.0\.0\.1:(\d+) pin=([a-f0-9]{32})$")
            assert match.group(2)==apin
            peer=f"fotr://127.0.0.1:{match.group(1)}#{apin}"
            soft,soft_port,soft_status=start_node(d/"softer",QOIN_REHEARSAL_IDENTITY=str(bid),QOIN_PEERS=peer)
            bv=soft_status.split(); assert bv[2]=="4" and bv[5]=="20" and bv[6]=="4"
            deadline=time.monotonic()+60
            while True:
                after=status(soft_port).split()
                if after[:6]==av[:6] and after[6]=="6": break
                if time.monotonic()>deadline:
                    raise RuntimeError(f"authenticated reorg failed: {after}; {soft.lines[-12:]}")
                time.sleep(.2)
            soft.stop()
            canonical=" ".join(after)
            audit_copy(softer_store,canonical)
            r,rport,rstatus=start_node(d/"softer",QOIN_REHEARSAL_IDENTITY=str(bid))
            assert rstatus==canonical and status(rport)==canonical
            print("PASS authenticated 3-block/work24 branch overtook 4-block/work20 branch; read-only replay and restart retained six fork records",flush=True)
        finally:
            for p in reversed(procs): p.stop()
    print("PASS authenticated rehearsal process integration (no public listener, no real funds)")

if __name__=="__main__":
    main()
