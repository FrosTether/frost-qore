#!/usr/bin/env bash
# Ephemeral GitHub Actions runner. Never point this test at a user's device.
set -euo pipefail
cd "$(dirname "$0")/.."
test "${GITHUB_ACTIONS:-}" = true
export PATH="$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$ANDROID_HOME/build-tools/35.0.0:$PATH"
export ANDROID_JAR="$ANDROID_HOME/platforms/android-35/android.jar"
# Keep modern and legacy SDK tools on the same job-local Android state.
export ANDROID_SDK_HOME="$RUNNER_TEMP/qna-android"
export ANDROID_USER_HOME="$ANDROID_SDK_HOME/.android"
export ANDROID_EMULATOR_HOME="$ANDROID_USER_HOME"
export ANDROID_AVD_HOME="$ANDROID_USER_HOME/avd"
mkdir -p "$ANDROID_AVD_HOME"
image="system-images;android-35;google_apis;x86_64"
sdkmanager --install "platforms;android-35" "build-tools;35.0.0" "emulator" "$image" >/dev/null
echo no | avdmanager create avd --name qnaCheck -k "$image" --path "$ANDROID_AVD_HOME/qnaCheck.avd" --force
test -f "$ANDROID_AVD_HOME/qnaCheck.ini"
avds="$(emulator -list-avds)"
printf '%s\n' "$avds"
grep -Fxq qnaCheck <<< "$avds"
if [[ -e /dev/kvm && ! -w /dev/kvm ]]; then
    sudo chgrp "$(id -gn)" /dev/kvm
    sudo chmod g+rw /dev/kvm
fi
# The API 35 emulator can require >7 GiB even with a 3 GiB partition.
# Reclaim only unused toolchains on the disposable GitHub-hosted Linux runner.
if [[ "${RUNNER_ENVIRONMENT:-}" == github-hosted ]]; then
    available_kib=$(df -Pk "$ANDROID_AVD_HOME" | awk 'NR==2 {print $4}')
    if (( available_kib < 12 * 1024 * 1024 )); then
        sudo rm -rf /usr/share/dotnet /opt/ghc /usr/local/share/boost
    fi
fi
df -h "$ANDROID_AVD_HOME"
available_kib=$(df -Pk "$ANDROID_AVD_HOME" | awk 'NR==2 {print $4}')
if (( available_kib < 9 * 1024 * 1024 )); then
    echo "Insufficient hosted runner disk for Android userdata and boot headroom" >&2
    exit 1
fi
export ANDROID_SERIAL=emulator-5554
emulator -avd qnaCheck -partition-size 3072 -port 5554 -no-window -no-metrics -no-snapshot -no-audio -no-boot-anim -gpu swiftshader_indirect -memory 2048 -cores 2 > "$RUNNER_TEMP/emulator.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
export STORE="$RUNNER_TEMP/test.p12" STORE_PASS="$(openssl rand -hex 24)"
keytool -genkeypair -keystore "$STORE" -storepass:env STORE_PASS -alias disposable -keyalg RSA -keysize 2048 -validity 1 -dname "CN=Ephemeral emulator"
SMOKE=1 ABI=x86_64 bash build.sh
for i in {1..120}; do
    kill -0 "$pid" 2>/dev/null || { tail -50 "$RUNNER_TEMP/emulator.log"; exit 1; }
    [[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
    sleep 2
done
adb shell input keyevent 82
# The phone key needs a screen lock. Smoke types this PIN.
adb shell svc power stayon true
adb shell locksettings set-pin 1337
# Android reacts to a new PIN a little later, and may put the lock screen over the app.
# Lock and unlock once with the PIN, so the phone is in the state a real owner leaves it in.
# Read the whole dump before matching: grep -q stops early, and under pipefail the
# broken pipe that leaves behind makes a locked screen read as unlocked.
locked() { local policy; policy="$(adb shell dumpsys window policy | tr -d '\r')"; grep -Eq '^ *showing=true' <<< "$policy"; }
sleep 3
adb shell input keyevent KEYCODE_SLEEP
for i in {1..20}; do locked && break; sleep 1; done
locked || { echo "The emulator did not lock" >&2; exit 1; }
# Type the PIN only once its field is on screen. Keys typed before that are lost or
# land as a short wrong PIN, and five wrong PINs lock the keyguard out for 30 seconds.
pin_field() {
    local ui
    adb shell uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1 || return 1
    ui="$(adb shell cat /data/local/tmp/ui.xml 2>/dev/null | tr -d '\r' || true)"
    grep -q 'pinEntry' <<< "$ui"
}
for i in {1..10}; do
    adb shell input keyevent KEYCODE_WAKEUP
    adb shell wm dismiss-keyguard
    for j in {1..10}; do pin_field && break; sleep 1; done
    # If the field never shows up, type anyway, as before.
    pin_field || echo "No PIN field seen on try $i" >&2
    adb shell input text 1337
    adb shell input keyevent 66
    for j in {1..5}; do locked || break; sleep 1; done
    locked || break
done
if locked; then
    echo "The emulator did not unlock" >&2
    adb shell dumpsys window | grep -E 'mCurrentFocus|mFocusedApp|showing=' || true
    adb logcat -d | grep -E 'Keyguard|LockSettings|lockout|Bouncer' | tail -60 || true
    exit 1
fi
adb install out/QoinMe.apk
timeout 800 adb shell am instrument -w dev.finux.qoin.genesis/dev.finux.qoin.Smoke | tee "$RUNNER_TEMP/smoke.log"
if ! grep -q FROST_QNA_PASS "$RUNNER_TEMP/smoke.log"; then
    adb shell dumpsys window | grep -E 'mCurrentFocus|mFocusedApp|showing=' || true
    adb logcat -d | grep -vE 'watchdog|VM exiting' | grep -E 'Qoin\.me|keystore2|AndroidRuntime|Keyguard|TrustManager|ActivityTaskManager: START|ANR in|PowerManagerService' | tail -120 || true
    exit 1
fi
bash tests/weaver.sh
