#!/usr/bin/env bash
# Run an icelinker on this Linux computer: a test-chain node, the sine checker
# and a block maker. Test coins have no value. Ctrl+C stops everything.
#
#   bash scripts/icelink.sh ADDRESS [OTHER_COMPUTER_IP]
#
# ADDRESS is your public Qoin.me address (64 characters), never a key.
# TONE=528 picks the solfeggio. SEAL=0 checks sines without making blocks.
set -euo pipefail
cd "$(dirname "$0")/.."
ADDRESS=${1:-}; PEER=${2:-}; TONE=${TONE:-528}; SEAL=${SEAL:-1}
RPC=${RPC:-35541}; PORT=${PORT:-47101}; DATA=${DATA:-$HOME/.frostweaver-node}
[[ $ADDRESS =~ ^[0-9a-f]{64}$ ]] || { echo "Usage: bash scripts/icelink.sh ADDRESS [OTHER_COMPUTER_IP]"; exit 1; }
for tool in cargo cmake c++; do
  command -v $tool >/dev/null || { echo "Missing $tool. Install it with: sudo apt install -y cargo cmake g++   (Rust 1.85 or newer; see https://rustup.rs)"; exit 1; }
done
[[ -n $PEER && $PEER != *:* ]] && PEER=$PEER:$PORT
cargo build --release --locked -p qoin-node -p frostweaver -p icelynx
bin=${CARGO_TARGET_DIR:-target}/release
# Started from a terminal, this script and everything it starts share one process group.
trap 'trap "" TERM; kill 0' EXIT
trap 'exit 0' INT TERM
mkdir -p "$DATA"
QOIN_PUBLIC_ADDR=0.0.0.0:$PORT QOIN_PEERS=$PEER "$bin/qoin-node" "$DATA" "$RPC" OM-REHEARSAL &
node=$!
sleep 2
kill -0 $node 2>/dev/null || { echo "The node did not start."; exit 1; }
"$bin/frostweaver" "$RPC" "$ADDRESS" --icelink | grep --line-buffered -v "better draws" &
if [[ $SEAL == 1 ]]; then
  (while kill -0 $node 2>/dev/null; do QOIN_TONE=$TONE "$bin/frostweaver" "$RPC" "$ADDRESS" 1 || sleep 5; done) &
fi
echo "In FrostWeaver, enter this as the node: $(hostname -I 2>/dev/null | awk '{print $1}'):$PORT"
wait $node
