#!/usr/bin/env bash
# Build FrozenGPT.apk: a full-screen Android shell for https://frozengpt.finux.tech.
# Same Gradle-free toolchain as Qoin.me and QoinWeaver (javac, d8, aapt2, apksigner).
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_JAR:?platform 35 android.jar}" "${STORE:?signing keystore}" "${STORE_PASS:?password in environment}"
alias_opt=()
[[ -n ${KEY_ALIAS:-} ]] && alias_opt=(--ks-key-alias "$KEY_ALIAS")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/app" "$tmp/classes" out
javac --release 8 -classpath "$ANDROID_JAR" -d "$tmp/classes" src/tech/finux/frozengpt/*.java
d8 --min-api 26 --lib "$ANDROID_JAR" --output "$tmp/app" $(find "$tmp/classes" -name '*.class')
aapt2 compile --dir res -o "$tmp/res.zip"
aapt2 link -I "$ANDROID_JAR" --manifest AndroidManifest.xml -o "$tmp/base.apk" "$tmp/res.zip"
(cd "$tmp/app" && zip -q "$tmp/base.apk" classes.dex)
zipalign -P 16 -f 4 "$tmp/base.apk" "$tmp/aligned.apk"
output=out/FrozenGPT.apk
apksigner sign --ks "$STORE" --ks-pass env:STORE_PASS "${alias_opt[@]}" --v4-signing-enabled false --out "$output" "$tmp/aligned.apk"
apksigner verify --verbose --print-certs "$output"
zipalign -c -P 16 4 "$output"
aapt dump badging "$output" | grep -E '^(package:|sdkVersion|targetSdkVersion|application:|launchable-activity:|uses-permission:)'
