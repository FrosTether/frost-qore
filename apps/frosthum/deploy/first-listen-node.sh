#!/usr/bin/env bash
# The first FrostHum listen node: a zero-value FrostQore OM-REHEARSAL node and
# the FrostHum app with its listen-to-mine gateway and block sealer.
#
# On a fresh Ubuntu or Debian server, as root, from a checkout of this branch:
#   sudo bash apps/frosthum/deploy/first-listen-node.sh
#
# 80% of every block goes to the people listening, split across their shares
# of the last 12 blocks. 20% goes to verifier nodes that rebuilt the previous
# block's sine. Running the node earns nothing. A
# share only gets through while its address is listening in FrostHum, and
# with no one listening no block is sealed.
#
# Afterwards:
#   app and API  http://SERVER:8314       (put HTTPS in front for passkeys and Drive)
#   miners       SERVER:47110             (QoinWeaver: NODE HOST:PORT)
#   fOTR v2      fotr://SERVER:47120#FP   (post-quantum, forward-secret: frostweaver, icelynx, verifiers)
# The node's own RPC stays on 127.0.0.1. Test coins have no value.
set -euo pipefail
[[ $EUID -eq 0 ]] || { echo "run with sudo" >&2; exit 1; }
HERE=$(cd "$(dirname "$0")/.." && pwd)          # apps/frosthum in this frost-qore checkout
SRC=/opt/src
NODE_PORT=35540 GATE_PORT=47110 FOTR_PORT=47120 WEB_PORT=8314

echo "== packages"
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq build-essential cmake git curl python3 ca-certificates >/dev/null

echo "== Rust 1.88 (for this build only)"
export RUSTUP_HOME=$SRC/rustup CARGO_HOME=$SRC/cargo PATH=$SRC/cargo/bin:$PATH
mkdir -p "$SRC"
[[ -x $SRC/cargo/bin/cargo ]] || curl -fsSL https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain 1.88.0 --no-modify-path

echo "== FrostQore (this checkout)"
ROOT=$(cd "$HERE/../.." && pwd)                 # the frost-qore checkout that holds apps/frosthum
(cd "$ROOT" && cargo build -q --release --locked -p qoin-node -p icelynx -p frostweaver -p fotrgate)
install -m 755 "$ROOT/target/release/"{qoin-node,icelynx,frostweaver,fotrgate} /usr/local/bin/

echo "== FrostHum app"
rm -rf /opt/frosthum.new && mkdir -p /opt/frosthum.new
cp -r "$HERE/web" "$HERE/server" /opt/frosthum.new/
rm -rf /opt/frosthum && mv /opt/frosthum.new /opt/frosthum

echo "== services"
cat > /etc/systemd/system/frosthum-node.service <<EOF
[Unit]
Description=FrostHum test node (FrostQore OM-REHEARSAL, zero value, loopback RPC only)
After=network.target
[Service]
DynamicUser=yes
StateDirectory=frosthum-node
ExecStart=/usr/local/bin/qoin-node /var/lib/frosthum-node $NODE_PORT OM-REHEARSAL
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
Restart=on-failure
[Install]
WantedBy=multi-user.target
EOF
cat > /etc/systemd/system/frosthum-listen.service <<EOF
[Unit]
Description=FrostHum app, listen-to-mine gateway and block sealer
After=frosthum-node.service
[Service]
DynamicUser=yes
StateDirectory=frosthum-listen
Environment=MQOIN_DATA=/var/lib/frosthum-listen MQOIN_HOST=0.0.0.0 MQOIN_PORT=$WEB_PORT
Environment=MQOIN_NODE_PORT=$NODE_PORT MQOIN_GATE_PORT=$GATE_PORT MQOIN_GATE_HOST=0.0.0.0 MQOIN_SEALER=1
ExecStart=/usr/bin/python3 /opt/frosthum/server/listen_server.py
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
Restart=on-failure
[Install]
WantedBy=multi-user.target
EOF
cat > /etc/systemd/system/frosthum-fotr.service <<EOF
[Unit]
Description=FrostHum fOTR v2 front for the listen gateway (ML-KEM-1024 + X25519, fresh keys per connection)
After=frosthum-listen.service
[Service]
DynamicUser=yes
StateDirectory=frosthum-fotr
ExecStart=/usr/local/bin/fotrgate /var/lib/frosthum-fotr/identity 0.0.0.0:$FOTR_PORT $GATE_PORT
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
Restart=on-failure
[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
systemctl disable --now frosthum-sealer 2>/dev/null || true
rm -f /etc/systemd/system/frosthum-sealer.service
systemctl daemon-reload
systemctl enable --now frosthum-node frosthum-listen frosthum-fotr

echo "== check"
for _ in $(seq 1 30); do icelynx $NODE_PORT >/dev/null 2>&1 && break; sleep 1; done
icelynx $NODE_PORT || { journalctl -u frosthum-node -n 20 --no-pager; exit 1; }
command -v ufw >/dev/null && ufw status | grep -q active && ufw allow $WEB_PORT/tcp >/dev/null && ufw allow $GATE_PORT/tcp >/dev/null && ufw allow $FOTR_PORT/tcp >/dev/null
IP=$(curl -fsS -4 --max-time 5 https://api.ipify.org || hostname -I | cut -d' ' -f1)
echo
echo "FrostHum is up on test coins."
echo "  App:    http://$IP:$WEB_PORT"
echo "  Miners: $IP:$GATE_PORT   (in QoinWeaver, NODE HOST:PORT)"
sleep 2
FP=$(journalctl -u frosthum-fotr -n 20 --no-pager | grep -o '#[0-9a-f]\{32\}' | tail -1)
echo "  fOTR:   fotr://$IP:$FOTR_PORT$FP   (frostweaver, icelynx and verifiers: post-quantum and forward-secret)"
