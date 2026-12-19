"""Optional local SoundCloud client. This module never receives wallet material."""
import argparse,base64,getpass,hashlib,http.client,http.server,json,secrets,sys,time,webbrowser
from pathlib import Path
from urllib.parse import urlencode,parse_qs,urlsplit

API="api.soundcloud.com"
AUTH="secure.soundcloud.com"
CALLBACK="http://127.0.0.1:38991/callback"
TRACK="https://soundcloud.com/dotonion-690287308/voluntaryistj-qoin-me"
HANDLE="voluntaryistj.qoin.me"

def request(host,method,path,token=None,form=None):
    headers={"Accept":"application/json"}
    body=None
    if token:
        headers["Authorization"]="OAuth "+token
    if form is not None:
        body=urlencode(form)
        headers["Content-Type"]="application/x-www-form-urlencoded"
    conn=http.client.HTTPSConnection(host,timeout=25)
    try:
        conn.request(method,path,body,headers)
        response=conn.getresponse()
        if response.status not in (200,201,204):
            raise ValueError("API returned HTTP "+str(response.status))
        return json.loads(response.read(2000000)) if response.status!=204 else {}
    finally:
        conn.close()

def authorize(client):
    state=secrets.token_urlsafe(32)
    verifier=secrets.token_urlsafe(64)
    challenge=base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    params=dict(client_id=client,redirect_uri=CALLBACK,response_type="code",state=state,
                code_challenge_method="S256",code_challenge=challenge)
    codes=[]
    class Callback(http.server.BaseHTTPRequestHandler):
        def log_message(self,*args):
            pass
        def do_GET(self):
            path=urlsplit(self.path)
            q=parse_qs(path.query)
            valid=(self.headers.get("Host")=="127.0.0.1:38991" and path.path=="/callback"
                   and q.get("state")==[state] and len(q.get("code",[]))==1)
            if valid:
                codes.append(q["code"][0])
            self.send_response(200 if valid else 400)
            self.send_header("Cache-Control","no-store")
            self.end_headers()
            self.wfile.write(b"Return to the local QOIN client.")
    with http.server.HTTPServer(("127.0.0.1",38991),Callback) as server:
        server.timeout=2
        if not webbrowser.open("https://"+AUTH+"/authorize?"+urlencode(params)):
            raise RuntimeError("Browser unavailable")
        deadline=time.monotonic()+180
        while not codes and time.monotonic()<deadline:
            server.handle_request()
    if not codes:
        raise TimeoutError("SoundCloud approval timeout")
    secret=getpass.getpass("Your own SoundCloud app client secret (local only): ")
    form=dict(grant_type="authorization_code",code=codes[0],client_id=client,
              client_secret=secret,redirect_uri=CALLBACK,code_verifier=verifier)
    return request(AUTH,"POST","/oauth/token",form=form)["access_token"]

def fingerprint(file):
    digest=hashlib.sha3_256()
    file.seek(0)
    while data:=file.read(65536):
        digest.update(data)
    return digest.hexdigest()

def upload(token,file,digest):
    boundary=secrets.token_hex(24)
    def part(name,value):
        return (f'--{boundary}\r\nContent-Disposition: form-data; name="track[{name}]"\r\n\r\n{value}\r\n').encode()
    start=part("title",HANDLE)+part("sharing","private")+(f'--{boundary}\r\nContent-Disposition: form-data; name="track[asset_data]"; filename="WAVEnote.wav"\r\nContent-Type: audio/wav\r\n\r\n').encode()
    end=f"\r\n--{boundary}--\r\n".encode()
    size=file.seek(0,2)
    if size!=57600044:
        raise ValueError("Only full WAVEnote files accepted")
    file.seek(0)
    if file.read(12)!=b'RIFF'+(size-8).to_bytes(4,"little")+b'WAVE':
        raise ValueError("WAV header mismatch")
    file.seek(0)
    conn=http.client.HTTPSConnection(API,timeout=90)
    try:
        conn.putrequest("POST","/tracks")
        conn.putheader("Authorization","OAuth "+token)
        conn.putheader("Content-Type","multipart/form-data; boundary="+boundary)
        conn.putheader("Content-Length",str(len(start)+size+len(end)))
        conn.endheaders()
        conn.send(start)
        seen=hashlib.sha3_256()
        while data:=file.read(65536):
            seen.update(data)
            conn.send(data)
        if seen.hexdigest()!=digest:
            raise ValueError("File changed")
        conn.send(end)
        response=conn.getresponse()
        if response.status not in (200,201,202):
            raise ValueError("Upload failed with HTTP "+str(response.status))
        return json.loads(response.read(2000000))
    finally:
        conn.close()

def main():
    p=argparse.ArgumentParser()
    p.add_argument("wav",type=Path)
    p.add_argument("--client-id")
    p.add_argument("--url",default=TRACK)
    p.add_argument("--metadata",type=Path)
    p.add_argument("--verify")
    p.add_argument("--upload-private",action="store_true")
    p.add_argument("--disconnect",action="store_true")
    args=p.parse_args()
    with args.wav.open("rb") as f:
        digest=fingerprint(f)
        print("Original file SHA3-256",digest)
        if args.verify and args.verify!=digest:
            raise ValueError("Fingerprint mismatch")
        data=dict(handle=HANDLE,reference_carrier_hz=741,original_sha3_256=digest,
                  url=args.url,ownership="unverified")
        if args.client_id:
            token=authorize(args.client_id)
            if args.disconnect:
                request(API,"POST","/disconnect",token)
                print("Disconnected")
                return
            me=request(API,"GET","/me",token)
            if args.upload_private:
                if args.verify!=digest or input("Upload this original privately to "+me["username"]+"? Type UPLOAD: ")!="UPLOAD":
                    raise ValueError("Expected fingerprint and local authorization required")
                track=upload(token,f,digest)
            else:
                track=request(API,"GET","/resolve?"+urlencode({"url":args.url}),token)
            owner=track["user"]
            same=any(me.get(k) and me[k]==owner.get(k) for k in ("urn","id"))
            if not same or track.get("kind","track")!="track":
                raise ValueError("This account does not own the track")
            link=urlsplit(track["permalink_url"])
            if link.scheme!="https" or link.hostname!="soundcloud.com":
                raise ValueError("Unexpected track URL")
            data.update(ownership="checked by local OAuth client",url="https://soundcloud.com"+link.path,
                        track=str(track.get("urn") or track["id"]),title=track["title"])
        elif args.upload_private or args.disconnect:
            raise ValueError("Registered client ID required")
        if args.metadata:
            with args.metadata.open("x") as out:
                json.dump(data,out,sort_keys=True,indent=2)
                out.write("\n")
if __name__=="__main__":
    try:
        main()
    except Exception as e:
        sys.exit("SoundCloud tool failed: "+(str(e) if type(e) is ValueError else type(e).__name__))
