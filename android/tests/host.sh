#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp "$CORE_DIR/linux/libqoin_wallet.so" "$tmp/"
gcc -O2 -Wall -Werror -Wextra -fPIC -shared -I"$JAVA_HOME/include" -I"$JAVA_HOME/include/linux" bridge.c -L"$tmp" -lqoin_wallet -Wl,-z,defs -o "$tmp/libqoin_android.so"
javac --release 8 -d "$tmp" src/dev/finux/qoin/{Vault,KeyFile}.java tests/Flow.java
LD_LIBRARY_PATH="$tmp" java -Xcheck:jni -Xss8m -cp "$tmp" -Djava.library.path="$tmp" dev.finux.qoin.Flow "$tmp"
