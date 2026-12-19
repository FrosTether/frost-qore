#!/usr/bin/env bash
set -euo pipefail
umask 077
root=$(cd "$(dirname "$0")/.." && pwd)
export PATH="$root/target/release:$root/bin:$PATH"
mode=${QOIN_NETWORK:-QTST}
[[ "$mode" == QDEV || "$mode" == QTST ]] || { echo 'Choose QDEV or QTST'; exit 1; }
dir=${1:-"${XDG_DATA_HOME:-$HOME/.local/share}/finux-qoin/$mode-v4"}
mkdir -p "$dir"
exec 9>>"$dir/.session.lock"
flock -n 9 || { echo 'Data directory already in use'; exit 1; }
if [[ "$mode" == QTST ]]; then
  export QTST_RECEIPTS="$dir/clock"
  net=$(qoin-node --qtst-id)
  if [[ -f "$dir/network" && "$(cat "$dir/network")" != "$net" ]]; then
    echo "Wrong data directory for QTST"; exit 1
  fi
  if [[ ! -f "$dir/network" ]]; then (set -C; echo "$net" >"$dir/network"); fi
else
  if [[ ! -f "$dir/network" ]]; then
    (set -C; python3 -c 'import secrets; print(secrets.token_hex(32))' >"$dir/network")
  fi
  net=$(cat "$dir/network")
  [[ "$net" != "$(qoin-node --qtst-id)" ]] || { echo 'Set QOIN_NETWORK=QTST'; exit 1; }
fi
a=${QOIN_PORT_A:-38471}
b=${QOIN_PORT_B:-38472}
qoin-node "$dir/A" "$a" "$net" >"$dir/A-$$.log" 2>&1 & pa=$!
qoin-node "$dir/B" "$b" "$net" >"$dir/B-$$.log" 2>&1 & pb=$!
relay_pid=
cleanup(){ if [[ -n $relay_pid ]]; then kill "$relay_pid" 2>/dev/null || true; wait "$relay_pid" 2>/dev/null || true; fi; kill "$pa" "$pb" 2>/dev/null || true; wait "$pa" "$pb" 2>/dev/null || true; }
trap cleanup EXIT
trap 'exit 130' INT TERM
for port in "$a" "$b"; do
  ready=no
  for i in {1..600}; do
    kill -0 "$pa" "$pb" || { echo "Node failed, check $dir logs"; exit 1; }
    if [[ $(icelynx "$port" 2>/dev/null || true) == "$mode $net "* ]]; then ready=yes; break; fi
    sleep 0.1
  done
  [[ $ready == yes ]] || { echo 'Startup timeout'; exit 1; }
done
echo "Zero-value $mode, localhost ports $a and $b. Data in $dir"
echo "Keep this terminal open. Ctrl+C stops both."
if [[ $mode == QTST ]]; then
  echo "QTST v4 • 150 s mixing + 150 s mastering • FrostSync 40 Hz"
  relay(){
    while kill -0 "$pa" "$pb" 2>/dev/null; do
      left=$(icelynx "$a" || true)
      right=$(icelynx "$b" || true)
      if [[ -n $left && -n $right && ${left% *} != "${right% *}" ]]; then
        icelynx "$a" sync "$b" || true
        icelynx "$b" sync "$a" || true
      fi
      sleep 2
    done
  }
  relay 9>&- >>"$dir/relay.log" 2>&1 & relay_pid=$!
fi
if [[ ${QOIN_GUI:-0} == 1 ]]; then qoin-desktop "$a" "$b"; else wait -n; fi
