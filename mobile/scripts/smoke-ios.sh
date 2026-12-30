#!/usr/bin/env bash
# Build for the simulator, start the app on one and wait for the core's result on its console. Needs macOS and Xcode.
set -euo pipefail
cd "$(dirname "$0")/.."
app=io.github.paolino.ckeri
xcodebuild -quiet -project ios/App/App.xcodeproj -scheme App -configuration Debug \
    -destination 'generic/platform=iOS Simulator' -derivedDataPath ios/build CODE_SIGNING_ALLOWED=NO build
device=$(xcrun simctl list devices available -j |
    jq -r '[.devices | to_entries[] | select(.key | contains("iOS")) | .value[] | select(.name | startswith("iPhone"))][0].udid // empty')
test -n "$device" || { echo "no iPhone simulator" >&2; exit 1; }
xcrun simctl bootstatus "$device" -b
xcrun simctl install "$device" ios/build/Build/Products/Debug-iphonesimulator/App.app
log=$(mktemp)
xcrun simctl launch --console-pty --terminate-running-process "$device" $app >"$log" 2>&1 &
trap 'xcrun simctl terminate "$device" $app || true' EXIT
for _ in $(seq "${SMOKE_SECONDS:-60}"); do
    if grep -o 'ckeri-smoke failed.*' "$log"; then exit 1; fi
    if grep -o 'ckeri-smoke ok ios 2 events' "$log"; then exit 0; fi
    sleep 1
done
echo "no result from the app" >&2
tail -50 "$log" >&2
exit 1
