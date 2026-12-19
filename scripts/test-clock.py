"""Verify the released binaries on fresh temporary data. No real wallet."""
import os, secrets, socket, subprocess, tempfile, time
from pathlib import Path
if not __debug__:
    raise SystemExit("Assertions required")
root=Path(__file__).resolve().parents[1]
os.environ.update(PATH=f"{root}/target/release:{root}/bin:"+os.environ["PATH"],QOIN_GUI="0",QOIN_NETWORK="QTST",QDEV_PASSWORD_PIPE="1")
def run(*args, password=None, reject=None):
    r=subprocess.run(args,input=password,capture_output=True,timeout=60)
    if reject:
        assert r.returncode and reject in r.stderr.decode(),r.stderr
    elif r.returncode:
        raise RuntimeError(r.stderr)
    return r.stdout.decode().strip()
def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1",0))
        return str(sock.getsockname()[1])
a,b=port(),port()
while a==b:b=port()
os.environ.update(QOIN_PORT_A=a,QOIN_PORT_B=b)
old="de78d243c1ca90761b54f63db1670cabdddcf0efbf08f37e2d954adec3879a27"
pw=(secrets.token_hex(24)+"\n").encode()
with tempfile.TemporaryDirectory() as d:
    os.environ["XDG_DATA_HOME"]=d
    os.chdir(d)
    run("qoin-node","old",a,old,reject="retired")
    print("PASS retired QTST rejected")
    for cycle in range(2):
        proc=subprocess.Popen(["bash",root/"start.sh"])
        try:
            for _ in range(200):
                assert proc.poll() is None
                try:
                    state=run("icelynx",a)
                    run("icelynx",b)
                    break
                except RuntimeError:time.sleep(.1)
            else:raise RuntimeError("startup")
            if cycle==0:
                assert state.split()[2]=="0" and state.split()[4]=="0.00000000"
                owner=run("qoinlocker","new","tmp.wallet",password=pw)
                name="clock-test.qoin.me"
                run("qoinlocker","register",a,"tmp.wallet",name,"reg.tx",password=pw)
                started=time.monotonic()
                with subprocess.Popen(["frostweaver",a,owner,"1","reg.tx"]) as miner:
                    for check in [2,145,155,295]:
                        time.sleep(max(0,started+check-time.monotonic()))
                        assert miner.poll() is None
                        assert all(run("icelynx",port).split()[4]=="0.00000000" for port in [a,b])
                        print("PASS zero issuance at",check,"seconds")
                    assert miner.wait(timeout=60)==0
                elapsed=time.monotonic()-started
                assert elapsed>=300
                print("PASS first payout after",round(elapsed,2),"seconds")
                state=run("icelynx",a)
                for _ in range(100):
                    if run("icelynx",b)==state:break
                    time.sleep(.1)
                assert run("icelynx",b)==state
                print("PASS zero start, one registration block, automatic relay")
                run("qoinlocker","backup-name",b,"tmp.wallet",name,"test.bundle",password=pw)
                assert run("qoinlocker","restore-name","test.bundle","restored.wallet",password=pw)==name+" "+owner
                print("PASS named backup and restore")
            assert state.split()[2]=="1" and state.split()[4]=="13.37082420"
            for p in (a,b):
                assert run("qoinlocker","resolve",p,name)==owner

                assert run("icelynx",p)==state
            print("PASS same single reward on both nodes", "after restart" if cycle else "after mining")
        finally:
            proc.terminate()
            proc.wait(timeout=15)
