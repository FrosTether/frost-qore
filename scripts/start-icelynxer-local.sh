#!/usr/bin/env bash
# Ubuntu local verifying node + the real IceLynx replay UI, not a mainnet launch.
set -euo pipefail
umask 077
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="${ICELYNXER_BIN_DIR:-$root/target/release}"
data="${ICELYNXER_DATA_ROOT:-${XDG_DATA_HOME:-$HOME/.local/share}/finux/icelynxer}"
node_port="${ICELYNXER_NODE_PORT:-35534}"
web_port="${ICELYNXER_WEB_PORT:-8088}"
for p in "$node_port" "$web_port"; do
  [[ "$p" =~ ^[0-9]{1,5}$ ]] && ((10#$p >= 1024 && 10#$p <= 65535)) || { echo "Use a valid unprivileged port."; exit 2; }
done
[[ "$node_port" != "$web_port" ]] || { echo "Choose separate node and viewer ports."; exit 2; }
for exe in qoin-node icelynx; do
  [[ -x "$bin/$exe" ]] || { echo "Missing verified binary: $exe"; exit 2; }
done
mkdir -p "$data"
# This launcher starts the distinct zero-value rehearsal profile only. It
# intentionally ignores environmental peer/public deployment settings.
env -u QOIN_PUBLIC_ADDR -u QOIN_PEERS -u QOIN_REHEARSAL_IDENTITY "$bin/qoin-node" "$data" "$node_port" OM-REHEARSAL &
node_pid=$!
viewer_pid=""; ai_pid=""
cleanup() {
  for p in "$ai_pid" "$viewer_pid" "$node_pid"; do
    [[ -z "$p" ]] || kill "$p" 2>/dev/null || true
  done
  wait 2>/dev/null || true
}
trap cleanup EXIT INT TERM
# Access only the exact local status frame, check the actual pinned network.
python3 - "$node_port" <<'PY'
import socket,struct,sys,time
net="51f0fe8daeb58d7b664a95bb287f79a7e9476bb2d11a80ac19f491773a4809ed"
def recv(s,n):
 b=b""
 while len(b)<n:
  k=s.recv(n-len(b))
  if not k: raise OSError("short reply")
  b+=k
 return b
for i in range(40):
 try:
  with socket.create_connection(("127.0.0.1",int(sys.argv[1])),timeout=1) as s:
   s.sendall(b"QDEV"+struct.pack(">I",6)+b"status")
   h=recv(s,8); n=int.from_bytes(h[4:],"big")
   if h[:4]!=b"QDEV" or n>256 or n<1: raise RuntimeError("wrong local response")
   f=recv(s,n).decode("ascii").split(" ")
   if len(f)!=7 or f[0]!="OM-REHEARSAL" or f[1]!=net: raise RuntimeError("wrong local node network")
   print("Local node reports pinned zero-value OM-REHEARSAL; explorer independently replays blocks.");break
 except OSError:time.sleep(.25)
else:raise SystemExit("Local node did not start")
PY
kill -0 "$node_pid" # don't attach to a different node on an already-used port
"$bin/icelynx" --http "127.0.0.1:$web_port" "127.0.0.1:$node_port" &
viewer_pid=$!
# Optional sample worker, explicit operator model setup only. The model
# server must already be local and file hash-pinned in this worker's home.
if [[ "${ICELYNXER_AI_ENABLE:-no}" == "yes" ]]; then
  : "${ICELYNXER_AI_HOME:?Specify the existing dedicated worker home}"
  : "${ICELYNXER_AI_MODEL_FILE:?Specify the pinned model file}"
  : "${ICELYNXER_AI_MODEL_NAME:?Specify the loaded model identifier}"
  : "${ICELYNXER_AI_BACKEND:?Specify the explicit local OpenAI-compatible backend}"
  FROZEN_HOME="$ICELYNXER_AI_HOME" frozen serve --worker --worker-sample --worker-node-port "$node_port" --model-file "$ICELYNXER_AI_MODEL_FILE" --model-name "$ICELYNXER_AI_MODEL_NAME" --local "$ICELYNXER_AI_BACKEND" --host 127.0.0.1 --port "${ICELYNXER_AI_PORT:-8724}" &
  ai_pid=$!
fi
url="http://127.0.0.1:$web_port/icelynxer"
for _ in $(seq 1 40); do
  if curl --noproxy '*' --fail --silent --max-time 2 "$url" >/dev/null; then break; fi
  sleep .25
done
kill -0 "$viewer_pid"
curl --noproxy '*' --fail --silent --max-time 2 "$url" >/dev/null
echo "IceLynxer local dashboard: $url"
echo "No production, mining or spend authorization was performed."
if [[ "${ICELYNXER_OPEN_BROWSER:-yes}" != "no" ]] && command -v xdg-open >/dev/null; then xdg-open "$url" >/dev/null 2>&1 || true; fi
# Terminate only our own child processes on close or failure.
wait -n "$node_pid" "$viewer_pid" ${ai_pid:+ "$ai_pid"}
