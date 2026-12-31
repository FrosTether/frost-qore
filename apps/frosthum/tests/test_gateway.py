"""Listen-to-mine gateway against a fake FrostQore node speaking QDEV."""
import importlib.util, os, socket, socketserver, struct, tempfile, threading, time
from pathlib import Path

seen = []
class FakeNode(socketserver.BaseRequestHandler):
    def handle(self):
        h = self.request.recv(8); n = struct.unpack('>I', h[4:])[0]
        cmd = self.request.recv(n).decode(); seen.append(cmd)
        out = ('OM-REHEARSAL ' + 'ab' * 32 + ' 7') if cmd == 'status' else ('ab' * 32 + ' 7 1000') if cmd == 'share-job' else ('queued for next template on this parent' if cmd.startswith('share') else 'ERR no')
        d = out.encode(); self.request.sendall(b'QDEV' + struct.pack('>I', len(d)) + d)
node = socketserver.ThreadingTCPServer(('127.0.0.1', 0), FakeNode)
threading.Thread(target=node.serve_forever, daemon=True).start()

os.environ.update(MQOIN_DATA=tempfile.mkdtemp(), MQOIN_NODE_PORT=str(node.server_address[1]), MQOIN_GATE_PORT='1')
spec = importlib.util.spec_from_file_location('ls', Path(__file__).parent.parent / 'server' / 'listen_server.py')
ls = importlib.util.module_from_spec(spec); spec.loader.exec_module(ls)
gate = ls.GateServer(('127.0.0.1', 0), ls.GateHandler)
threading.Thread(target=gate.serve_forever, daemon=True).start()

def rpc(cmd):
    with socket.create_connection(gate.server_address, timeout=5) as s:
        ls.qdev_send(s, cmd); return ls.qdev_read(s)

owner, parent = 'cd' * 32, 'ef' * 32
assert rpc('status').startswith('OM-REHEARSAL')
assert 'not listening' in rpc(f'share {parent} {owner} 42 852')
assert not any(c.startswith('share') for c in seen)            # nothing reached the node
ls.listening[owner] = time.time()                              # a heartbeat while playing
ls.listen_tone[owner] = 852                                    # its wallet was made under 852 Hz
assert 'solfeggio' in rpc(f'share {parent} {owner} 42 528')    # a share naming another tone is refused
assert 'malformed' in rpc(f'share {parent} {owner} 42') or 'not allowed' in rpc(f'share {parent} {owner} 42')
assert rpc(f'share {parent} {owner} 42 852').startswith('queued')
for i in range(3): rpc(f'share {parent} {owner} {43 + i} 852')
assert 'limit' in rpc(f'share {parent} {owner} 99 852')             # 4 shares per block per address
assert 'not allowed' in rpc('template ' + owner)
assert rpc(f'verify {parent} {owner} 5') == 'ERR no'                 # verify goes straight to the node
assert any(c.startswith('verify ') for c in seen)                # mining-round commands stay private
ls.listening[owner] = time.time() - 60                          # stopped listening
assert 'not listening' in rpc(f'share {"aa" * 32} {owner} 7 852')
# sealer payee: a listener with shares in the current block, never the operator
ls.gate_counts.clear(); ls.listening.clear(); ls.listen_tone.clear()
assert ls.pick_sealer_payee() is None                           # nobody listening: no block
other = '12' * 32
ls.listening[other] = time.time()
assert ls.pick_sealer_payee() is None                           # no tone heard yet: can't record its mint
ls.listen_tone.update({other: 174, owner: 852})
assert ls.pick_sealer_payee() == other                          # anyone listening when no shares yet
ls.gate_counts[(owner, 'ab' * 32)] = 3                          # fake node's share-job parent is ab..ab
assert ls.pick_sealer_payee() == owner                          # whoever mined in this block
print('PASS listen gateway: reads pass, shares only while listening and under the wallet\'s tone, 4 per block, private commands refused')
