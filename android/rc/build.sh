#!/bin/bash
set -eu
: "${ANDROID_JAR:?Set path to API 35 android.jar}"
: "${CC_aarch64_linux_android:?Set path to Android API 30 clang}"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/classes" "$out/lib/arm64-v8a"
"$CC_aarch64_linux_android" -shared -Wl,-z,max-page-size=16384 -Wl,--no-undefined -o "$out/lib/arm64-v8a/libpreview.so" android/rc/preview.c target/aarch64-linux-android/release/libqoin_wallet.a -ldl -llog -lm
javac --release 11 -classpath "$ANDROID_JAR" -d "$out/classes" android/rc/Import.java
d8 --lib "$ANDROID_JAR" --min-api 30 --output "$out" "$out"/classes/tech/finux/qoinlocker/rc/*.class
aapt2 link -I "$ANDROID_JAR" --manifest android/rc/AndroidManifest.xml -o "$out/app.apk"
(cd "$out"; zip -q app.apk classes.dex lib/arm64-v8a/libpreview.so)
zipalign -f -p 4 "$out/app.apk" "$out/aligned.apk"
keytool -genkeypair -alias rc -keyalg RSA -keysize 3072 -keystore "$out/key.p12" -storepass testonly -validity 90 -dname 'CN=QoinLocker disposable RC'
apksigner sign --ks "$out/key.p12" --ks-pass pass:testonly --out QoinLocker-RC.apk "$out/aligned.apk"
apksigner verify --verbose QoinLocker-RC.apk
