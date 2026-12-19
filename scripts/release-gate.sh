#!/usr/bin/env bash
# Run explicitly before proposing release. Never publish or deploy here.
set -euo pipefail
cd "$(dirname "$0")/.."
bash scripts/test-workspace.sh
cargo test --locked -p qoin-primitives --features audit-asert --test limits
echo "Additional public-network, hardware and independent review gates remain open." >&2
exit 1
