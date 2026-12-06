#!/usr/bin/env bash
# Flash the decoder firmware into the STM32H573 and collect its RTT report,
# as hardware/stm32-measurements/decoder-footprint/scripts/run-on-board.sh
# does, with a longer limit: the review model's walks take minutes per
# image at 64 MHz.
#
#   run-walks-on-board.sh <firmware.elf> <report.log>
#
# BOARD_HOST (default sesimbra) names the host the board hangs off;
# BOARD_TIMEOUT (default 3600) the seconds before a hang ends the run. The
# board is shared: every use holds /tmp/air-gap-signer-board.lock on that
# host. probe-rs writes only the flash pages the firmware occupies; it never
# touches option bytes.
set -euo pipefail

elf=$1
report=$2
host=${BOARD_HOST:-sesimbra}
limit=${BOARD_TIMEOUT:-3600}
chip=STM32H573II

remote=/tmp/review-walks-$$.elf
scp -q "$elf" "$host:$remote"
ssh "$host" "set -e; probe_rs=\$(nix build --no-link --print-out-paths nixpkgs#probe-rs-tools)/bin/probe-rs; \
  \$probe_rs --version; \
  set +e; flock /tmp/air-gap-signer-board.lock \
  timeout $limit \$probe_rs run --chip $chip --no-location --disable-progressbars $remote; \
  status=\$?; rm -f $remote; exit \$status" | tee "$report"
