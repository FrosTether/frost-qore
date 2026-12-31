"""Runs the listen server without a node: it serves the app and counts listening, and mints nothing."""
import importlib.util, json, sys, tempfile, threading, time, urllib.request, urllib.error, os
from pathlib import Path

tmp = tempfile.mkdtemp()
os.environ['MQOIN_DATA'] = tmp
spec = importlib.util.spec_from_file_location('ls', Path(__file__).parent.parent / 'server' / 'listen_server.py')
ls = importlib.util.module_from_spec(spec); spec.loader.exec_module(ls)
ls.LISTEN_SECONDS = 3
ls.DATA.mkdir(parents=True, exist_ok=True)
srv = ls.http.server.ThreadingHTTPServer(('127.0.0.1', 0), ls.Handler)
threading.Thread(target=srv.serve_forever, daemon=True).start()
base = f'http://127.0.0.1:{srv.server_address[1]}'

def call(path, body=None):
    req = urllib.request.Request(base + path, data=None if body is None else json.dumps(body).encode(),
                                 headers={'Content-Type': 'application/json'})
    try:
        with urllib.request.urlopen(req) as r: return r.status, json.loads(r.read())
    except urllib.error.HTTPError as e: return e.code, json.loads(e.read())

cfg = call('/api/config')[1]
assert 'reward' not in cfg and cfg['mint'] == 'mining only', cfg
assert len(call('/api/blocks?n=5')[1]['blocks']) == 5
with urllib.request.urlopen(base + '/') as r: assert b'mQoin' in r.read()
assert urllib.request.urlopen(base + '/sine4.js').status == 200
try: urllib.request.urlopen(base + '/../server/listen_server.py'); raise SystemExit('path escape')
except urllib.error.HTTPError as e: assert e.code == 404
addr = 'ab' * 32
assert call('/api/listen/start', {'address': 'nope'})[0] == 400
sid = call('/api/listen/start', {'address': addr})[1]['session']
for _ in range(4):
    time.sleep(1); code, r = call('/api/listen/beat', {'session': sid, 'tone': 528}); assert code == 200
assert r['listened'] >= 3 and ls.listening[addr] and ls.listen_tone[addr] == 528
assert call('/api/listen/claim', {'session': sid})[0] == 404        # no fixed payout any more
e = call('/api/rewards?address=' + addr)[1]
assert e['earned'] == [] and e['balance'] is None, e                # no node: nothing minted
assert not any(Path(tmp).glob('rewards.jsonl'))
print('PASS listen server: no fixed payout; listening is counted for the gateway; rewards come only from the chain')
