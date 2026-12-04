#!/usr/bin/env bash
# Flash the measurement firmware into the STM32H573 and collect its RTT
# report.
#
#   run-on-board.sh <firmware.elf> <report.log>
#
# The board hangs off the ST-LINK of the host named by BOARD_HOST
# (default: sesimbra). The board is shared: every use holds
# /tmp/air-gap-signer-board.lock on that host. probe-rs writes only the
# flash pages the firmware occupies; it never touches option bytes.
#
# Where the probe's USB device is not open to the user, set
# BOARD_PROBE_AS_ROOT=1: only the probe-rs binary then runs under sudo;
# fetching it with nix stays unprivileged.
set -euo pipefail

elf=$1
report=$2
host=${BOARD_HOST:-sesimbra}
chip=STM32H573II
as_root=${BOARD_PROBE_AS_ROOT:-0}

sudo=
[[ $as_root == 1 ]] && sudo="sudo -n"

remote=/tmp/decoder-footprint-$$.elf
scp -q "$elf" "$host:$remote"
# probe-rs ends the run when the firmware calls the semihosting exit; its
# exit status is the firmware's. A hang ends on the timeout instead.
ssh "$host" "set -e; probe_rs=\$(nix build --no-link --print-out-paths nixpkgs#probe-rs-tools)/bin/probe-rs; \
  \$probe_rs --version; \
  set +e; flock /tmp/air-gap-signer-board.lock \
  timeout 600 $sudo \$probe_rs run --chip $chip --no-location --disable-progressbars $remote; \
  status=\$?; rm -f $remote; exit \$status" | tee "$report"
