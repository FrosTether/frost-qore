#!/usr/bin/env bash
# Called by emulator.sh with a booted emulator: run FrostWeaver against a real node on the runner.
set -euo pipefail
cd "$(dirname "$0")/../.."
target=x86_64-linux-android
export CC_x86_64_linux_android="$NDK/x86_64-linux-android33-clang" CXX_x86_64_linux_android="$NDK/x86_64-linux-android33-clang++" AR_x86_64_linux_android="$NDK/llvm-ar"
export ANDROID_NDK_ROOT="${NDK%/toolchains/*}"
CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" \
  cargo build --locked --release -p frostweaver --bin frostweaver --target $target
cargo build --locked --release -p qoin-node
SMOKE=1 ABI=x86_64 WEAVER_BIN="$PWD/target/$target/release/frostweaver" bash android/weaver/build.sh
data=$(mktemp -d)
QOIN_PUBLIC_ADDR=0.0.0.0:47101 target/release/qoin-node "$data" 35541 OM-REHEARSAL > "$RUNNER_TEMP/node.log" 2>&1 &
node=$!
sleep 2; kill $node; wait $node || true
cp android/tests/fixtures/rehearsal/*.blk "$data"/OM-REHEARSAL/*/
QOIN_PUBLIC_ADDR=0.0.0.0:47101 target/release/qoin-node "$data" 35541 OM-REHEARSAL > "$RUNNER_TEMP/node.log" 2>&1 &
node=$!
trap 'kill $node 2>/dev/null || true' EXIT
adb install android/weaver/out/FrostWeaver.apk
adb logcat -c || true
timeout 240 adb shell am instrument -r -w dev.finux.qoin.weaver/dev.finux.qoin.weaver.WeaverSmoke > "$RUNNER_TEMP/weaver.log" 2>&1 &
run=$!
mkdir -p dist/screens
for _ in $(seq 1 220); do
  kill -0 $run 2>/dev/null || break
  if grep -q WEAVER_MINING "$RUNNER_TEMP/weaver.log"; then adb exec-out screencap -p > dist/screens/frostweaver.png; break; fi
  sleep 1
done
wait $run || true
cat "$RUNNER_TEMP/weaver.log"; tail -5 "$RUNNER_TEMP/node.log"
grep -q WEAVER_PASS "$RUNNER_TEMP/weaver.log" || { adb logcat -d | grep -iE "AndroidRuntime|frostweaver|finux" | tail -60; exit 1; }
