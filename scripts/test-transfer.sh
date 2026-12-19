#!/usr/bin/env bash
set -euo pipefail
umask 077
root=$(cd "$(dirname "$0")/.." && pwd)
export PATH="$root/target/release:$root/bin:$PATH"
unset QOIN_FULL
if [[ ${QOIN_NETWORK:-QTST} == QTST ]]; then exec python3 -u "$root/scripts/test-clock.py"; fi
[[ ${QOIN_NETWORK:-QDEV} =~ ^(QDEV|QTST)$ ]] || exit 1
for exe in qoin-node qoinlocker frostweaver icelynx qoin-tape-b; do
  [[ -x "$root/target/release/$exe" || -x "$root/bin/$exe" ]] || { echo "Build first with scripts/build-linux.sh"; exit 1; }
done
run=$(mktemp -d "${QOIN_RUN_PARENT:-$PWD}/${QOIN_NETWORK:-QDEV}.XXXXXXXX")
echo "Isolated zero-value ${QOIN_NETWORK:-QDEV} run in $run"
cd "$run"
exec > >(tee run.log) 2>&1
python3 -u "$root/scripts/transfer.py"
