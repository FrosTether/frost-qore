#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
mkdir -p logs
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
args=(--workspace --release --locked)
if [[ ${QOIN_DESKTOP:-0} == 1 ]]; then args+=(--features frostweaver/desktop); fi
cargo build "${args[@]}" 2>&1 | tee "logs/build-$(date -u +%Y%m%dT%H%M%SZ)-$$.log"
