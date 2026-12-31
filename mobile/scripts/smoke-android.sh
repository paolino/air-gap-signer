#!/usr/bin/env bash
# Install the debug build on the attached emulator or phone and wait for the core's result in its log.
set -euo pipefail
cd "$(dirname "$0")/.."
app=io.github.paolino.ckeri
adb install -r android/app/build/outputs/apk/debug/app-debug.apk
adb shell am force-stop $app
adb logcat -c
adb shell am start -W -n $app/.MainActivity
for _ in $(seq "${SMOKE_SECONDS:-60}"); do
    log=$(adb logcat -d)
    if grep -o 'ckeri-smoke failed.*' <<<"$log"; then exit 1; fi
    if grep -o 'ckeri-smoke ok android 2 events' <<<"$log"; then exit 0; fi
    sleep 1
done
echo "no result from the app" >&2
adb logcat -d | grep -iE 'capacitor|chromium|AndroidRuntime' | tail -50 >&2 || true
exit 1
