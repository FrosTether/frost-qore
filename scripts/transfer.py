"""Exercise the installed Rust processes. No keys or passwords in evidence."""
import hashlib
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import time
import wave

if not __debug__:
    raise SystemExit("Assertions required")
os.environ["QDEV_PASSWORD_PIPE"]="1"
qtst=os.getenv("QOIN_NETWORK")=="QTST"
network=subprocess.check_output(["qoin-node","--qtst-id"],text=True).strip() if qtst else secrets.token_hex(32)
pw=(secrets.token_hex(32)+"\n").encode()
nodes={}
def run(*args, password=None, failure=None, show=False):
    proc=subprocess.run(list(map(str,args)),input=password,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=180)
    out=proc.stdout.decode().strip()
    if failure:
        assert proc.returncode and failure in proc.stderr.decode(),(args,proc.stderr)
        print("PASS expected rejection",failure)
    elif proc.returncode:
        raise RuntimeError((args,proc.stderr.decode(),out))
    elif show:
        print(out)
    return out

def start(name):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        port=sock.getsockname()[1]
    with open(name+".log","ab") as log:
        p=subprocess.Popen(["qoin-node",name,str(port),network],stdout=log,stderr=subprocess.STDOUT)
    nodes[name]=p
    for _ in range(400):
        if p.poll() is not None:
            raise RuntimeError(name+" startup failed")
        try:
            status=run("icelynx",port)
            assert status.split()[1]==network
            print(name,"pid",p.pid,"port",port,status)
            return port
        except RuntimeError:
            time.sleep(.1)
    raise RuntimeError("Node startup timeout")
def stop():
    for p in nodes.values():
        if p.poll() is None:
            p.terminate()
        p.wait(timeout=10)
    nodes.clear()
def wallet(*args,**kwargs):
    return run("qoinlocker",*args,password=pw,**kwargs)
def sign(port,path,*args):
    if qtst:
        return wallet("sign-qtst",path,run("icelynx",port).split()[3],*args)
    return wallet("sign",path,network,*args)
def mine(port,addr,n=1,*args,**kw):
    return run("frostweaver",port,addr,n,*args,show=True,**kw)
def sync(a,b):
    run("icelynx",a,"sync",b,show=True)
    assert run("icelynx",a).split()[:6]==run("icelynx",b).split()[:6]
def balances(port):
    return [run("qoinlocker","balance",port,addr,show=True) for addr in [A,B]]
def get(line,key):
    return re.search(r"\b"+key+"=([0-9a-f]{64})",line).group(1)
try:
    a,b=start("node-A"),start("node-B")
    A=wallet("new","a.wallet")
    B=wallet("new","b.wallet")
    assert A!=B
    print("A",A,"B",B)
    assert wallet("backup","a.wallet","a.backup")==A
    run("qoinlocker","address","a.wallet",password=b"incorrect password\n",failure="wrong password")
    first=mine(a,A)
    assert "payout=13.37082420" in first
    sync(a,b)
    assert balances(b)[0]=="available=0.00000000 immature=13.37082420"
    block=get(first,"block")
    run("qoin-tape-b",block,"QDEV-first.wav",show=True)
    with wave.open("QDEV-first.wav") as f:
        assert (f.getnframes(),f.getnchannels(),f.getframerate(),f.getsampwidth())==(14400000,2,48000,2)
    assert Path("QDEV-first.wav").stat().st_size==57600044
    digest=hashlib.sha3_256()
    with open("QDEV-first.wav","rb") as f:
        while data:=f.read(65536):
            digest.update(data)
    print("WAV SHA3-256",digest.hexdigest())
    tx1=sign(a,"a.wallet",get(first,"cb"),B,133700000,1000,"ab.tx")
    mine(a,A,1,"ab.tx",failure="immature")
    mine(a,A,59)
    sync(a,b)
    assert balances(b)[0].startswith("available=13.37082420 ")
    if qtst:
        mine(a,A,1,"ab.tx",failure="expired or wrong spend anchor")
        tx1=sign(a,"a.wallet",get(first,"cb"),B,133700000,1000,"fresh.tx")
    mine(a,A,1,"fresh.tx" if qtst else "ab.tx")
    sync(a,b)
    assert "tx="+tx1 in run("icelynx",b,60,show=True)
    assert balances(b)[1]=="available=1.33700000 immature=0.00000000"
    mine(b,B,1,"fresh.tx" if qtst else "ab.tx",failure="spent input")
    tx2=sign(b,"b.wallet",tx1,A,50000000,1000,"ba.tx")
    mine(b,B,1,"ba.tx")
    sync(b,a)
    assert "tx="+tx2 in run("icelynx",a,61,show=True)
    before=balances(a)
    assert before==balances(b)
    assert before[1].startswith("available=0.83699000 ")
    stop()
    a,b=start("node-A"),start("node-B")
    assert before==balances(a)==balances(b)
    assert wallet("restore","a.backup","restored.wallet")==A
    print("PASS restart balances and encrypted restore")
    # Create conflicting branches during isolation. Winning branch spends
    # an output from the first transfer with the restored signing key.
    mine(a,A)
    tx3=sign(b,"restored.wallet",tx2,B,10000000,1000,"restored.tx")
    mine(b,B,1,"restored.tx")
    mine(b,B)
    sync(b,a)
    assert "tx="+tx3 in run("icelynx",a,62,show=True)
    assert balances(a)==balances(b)
    stop()
    a,b=start("node-A"),start("node-B")
    assert run("icelynx",a).split()[:6]==run("icelynx",b).split()[:6]
    assert balances(a)==balances(b)
    print("PASS partition recovery, heavier branch, restored-key signature and second restart")
    if qtst:
        name="roundtrip.qoin.me"
        assert wallet("register",a,"a.wallet",name,"reg.tx")==A
        mine(a,A,1,"reg.tx")
        sync(a,b)
        assert run("qoinlocker","resolve",b,name)==A
        assert "registered="+name in run("icelynx",b,64)
        wallet("register",b,"b.wallet",name,"dupe.tx")
        mine(b,B,1,"dupe.tx",failure="name already registered")
        wallet("backup-name",b,"b.wallet",name,"wrong.bundle",failure="different wallet")
        assert not Path("wrong.bundle").exists()
        wallet("backup-name",b,"a.wallet",name,"test.bundle")
        assert Path("test.bundle").stat().st_mode & 0o777 == 0o600
        damaged=bytearray(Path("test.bundle").read_bytes())
        damaged[50]^=1
        Path("damaged.bundle").write_bytes(damaged)
        wallet("restore-name","damaged.bundle","bad.wallet",failure="damaged bundle")
        run("qoinlocker","restore-name","test.bundle","bad.wallet",password=b"incorrect password\n",failure="wrong password")
        assert not Path("bad.wallet").exists()
        stop()
        assert wallet("restore-name","test.bundle","fresh.wallet")==name+" "+A
        assert wallet("address","fresh.wallet")==A
        wallet("restore-name","test.bundle","fresh.wallet",failure="cannot create new file")
        a,b=start("node-A"),start("node-B")
        assert run("qoinlocker","resolve",a,name)==A
        assert run("qoinlocker","resolve",b,name)==A
        print("PASS QTST registration, relay, duplicate rejection, encrypted bundle, offline restore and restart")
    print("PASS QTST" if qtst else "PASS QDEV",network,"A-to-B",tx1,"B-to-A",tx2)
finally:
    stop()
