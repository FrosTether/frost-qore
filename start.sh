#!/usr/bin/env bash
set -euo pipefail
umask 077
cd "$(dirname "$0")"
if [[ -f SHA256SUMS ]]; then sha256sum --quiet -c SHA256SUMS; fi
export QOIN_NETWORK=QTST QOIN_GUI=${QOIN_GUI:-1}
exec bash scripts/start-devnet.sh
