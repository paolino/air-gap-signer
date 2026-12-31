#!/usr/bin/env bash
# Build for the simulator, start the app on one and wait for the core's result on its console. Needs macOS and Xcode.
set -euo pipefail
cd "$(dirname "$0")/.."
app=io.github.paolino.ckeri
out=ios/build/smoke
mkdir -p "$out"
xcodebuild -quiet -project ios/App/App.xcodeproj -scheme App -configuration Debug \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath ios/build CODE_SIGNING_ALLOWED=NO build
device=$(xcrun simctl list devices available -j |
    jq -r '[.devices | to_entries[] | select(.key | contains("iOS")) | .value[] | select(.name | startswith("iPhone"))][0].udid // empty')
test -n "$device" || { echo "no iPhone simulator" >&2; exit 1; }
echo "booting $device"
xcrun simctl bootstatus "$device" -b >"$out/boot.log"
echo "installing"
xcrun simctl install "$device" ios/build/Build/Products/Debug-iphonesimulator/App.app
echo "starting"
log=$out/console.log
xcrun simctl launch --console-pty --terminate-running-process "$device" $app >"$log" 2>&1 &
trap 'xcrun simctl terminate "$device" $app || true' EXIT
# A simulator booted for the first time can take minutes to start an app.
for _ in $(seq "${SMOKE_SECONDS:-300}"); do
    if grep -o 'ckeri-smoke failed.*' "$log"; then exit 1; fi
    if grep -o 'ckeri-smoke ok ios 2 events' "$log"; then exit 0; fi
    sleep 1
done
echo "no result from the app" >&2
tail -50 "$log" >&2
xcrun simctl io "$device" screenshot "$out/screen.png" >&2 || true
xcrun simctl spawn "$device" log show --last 6m --style compact \
    --predicate 'process == "App" OR eventMessage CONTAINS "io.github.paolino.ckeri"' >"$out/device.log" || true
exit 1
