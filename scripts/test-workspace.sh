#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
mkdir -p logs
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
{
  rustc --version --verbose
  cargo --version
  cargo fmt --all -- --check
  cargo clippy --locked --workspace --all-targets --features frostweaver/desktop -- -D warnings
  cargo test --locked --workspace --features frostweaver/desktop
  echo "Workspace checks passed. Independent public release gates remain open."
} 2>&1 | tee "logs/tests-$(date -u +%Y%m%dT%H%M%SZ)-$$.log"
