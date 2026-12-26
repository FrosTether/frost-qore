#!/usr/bin/env bash
# Build FrostWeaver.apk: the frostweaver listener and miner as a native binary plus a small UI.
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_JAR:?platform 35 android.jar}" "${STORE:?signing keystore}" "${STORE_PASS:?password in environment}" "${WEAVER_BIN:?frostweaver built for the Android target}"
abi=${ABI:-arm64-v8a}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/app/lib/$abi" "$tmp/classes" out
# Android installs only lib*.so files, and lets the app run them from nativeLibraryDir.
cp "$WEAVER_BIN" "$tmp/app/lib/$abi/libfrostweaver.so"
chmod 755 "$tmp/app/lib/$abi/libfrostweaver.so"
manifest=AndroidManifest.xml
src=(../src/dev/finux/qoin/Node.java src/dev/finux/qoin/weaver/*.java)
release=8
if [[ ${SMOKE:-0} == 1 ]]; then
    # Only in the short-lived emulator test APK.
    manifest="$tmp/AndroidManifest.xml"
    sed '/<\/manifest>/i\    <instrumentation android:name="dev.finux.qoin.weaver.WeaverSmoke" android:targetPackage="dev.finux.qoin.weaver" />' AndroidManifest.xml > "$manifest"
    src+=(../tests/WeaverSmoke.java)
    release=11
fi
javac --release $release -classpath "$ANDROID_JAR" -d "$tmp/classes" "${src[@]}"
d8 --min-api 33 --lib "$ANDROID_JAR" --output "$tmp/app" $(find "$tmp/classes" -name '*.class')
aapt2 compile --dir ../res -o "$tmp/res.zip"
aapt2 link -I "$ANDROID_JAR" --manifest "$manifest" -o "$tmp/base.apk" "$tmp/res.zip"
(cd "$tmp/app" && zip -q "$tmp/base.apk" classes.dex lib/"$abi"/*.so)
zipalign -P 16 -f 4 "$tmp/base.apk" "$tmp/aligned.apk"
output=out/FrostWeaver.apk
apksigner sign --ks "$STORE" --ks-pass env:STORE_PASS --v4-signing-enabled false --out "$output" "$tmp/aligned.apk"
apksigner verify --verbose "$output"
zipalign -c -P 16 4 "$output"
aapt dump badging "$output" | grep -E '^(package:|sdkVersion|application:|native-code:|launchable-activity:|uses-permission:)'
