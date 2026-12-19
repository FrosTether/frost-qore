#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_JAR:?platform 35 android.jar}" "${STORE:?signing keystore}" "${STORE_PASS:?password in environment}" "${CORE_DIR:?compiled library directory}" "${NDK:?LLVM bin directory}"
abi=${ABI:-arm64-v8a}
case "$abi" in
  arm64-v8a) cc=aarch64-linux-android33-clang ;;
  x86_64) cc=x86_64-linux-android33-clang ;;
  *) exit 1 ;;
esac
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
lib="$tmp/app/lib/$abi"
mkdir -p "$lib" "$tmp/classes" out
cp "$CORE_DIR/$abi/libqoin_wallet.so" "$lib/"
"$NDK/$cc" -Wall -Wextra -Werror -O2 -fvisibility=hidden -fPIC -shared bridge.c -L"$lib" -lqoin_wallet -Wl,-z,defs,-z,max-page-size=16384,-z,relro,-z,now -o "$lib/libqoin_android.so"
manifest=AndroidManifest.xml
src=(src/dev/finux/qoin/*.java)
if [[ ${SMOKE:-0} == 1 ]]; then
    manifest="$tmp/AndroidManifest.xml"
    sed '/<\/manifest>/i\    <instrumentation android:name="dev.finux.qoin.Smoke" android:targetPackage="dev.finux.qoin.genesis" />' AndroidManifest.xml > "$manifest"
    src+=(tests/Smoke.java tests/Flow.java)
fi
javac --release 8 -classpath "$ANDROID_JAR" -d "$tmp/classes" "${src[@]}"
d8 --min-api 33 --lib "$ANDROID_JAR" --output "$tmp/app" "$tmp/classes/dev/finux/qoin/"*.class
aapt2 compile --dir res -o "$tmp/res.zip"
aapt2 link -I "$ANDROID_JAR" --manifest "$manifest" -o "$tmp/base.apk" "$tmp/res.zip"
(cd "$tmp/app" && zip -q "$tmp/base.apk" classes.dex lib/"$abi"/*.so)
zipalign -P 16 -f 4 "$tmp/base.apk" "$tmp/aligned.apk"
output=out/QoinMe.apk
apksigner sign --ks "$STORE" --ks-pass env:STORE_PASS --v4-signing-enabled false --out "$output" "$tmp/aligned.apk"
apksigner verify --verbose --print-certs "$output"
zipalign -c -P 16 4 "$output"
aapt dump badging "$output" |grep -E '^(package:|sdkVersion|targetSdkVersion|application:|native-code:|launchable-activity:|uses-permission:)'
