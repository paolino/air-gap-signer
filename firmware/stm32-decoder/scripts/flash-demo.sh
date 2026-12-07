#!/usr/bin/env bash
# Flash the kit's demo into the STM32H573, reset it, and print what it
# reports over the debug channel (its display's start-up registers and the
# page drawn). The demo keeps running after this script, as at power-on.
#
#   flash-demo.sh <kit-demo.elf>
#
# BOARD_HOST (default sesimbra) names the host the board hangs off;
# ATTACH_SECONDS (default 10) how long its report is followed. The
# board is shared: every use holds /tmp/air-gap-signer-board.lock on that
# host. probe-rs writes only the flash pages the firmware occupies; it never
# touches option bytes.
set -euo pipefail

elf=$1
host=${BOARD_HOST:-sesimbra}
chip=STM32H573II
attach=${ATTACH_SECONDS:-10}

remote=/tmp/kit-demo-$$.elf
scp -q "$elf" "$host:$remote"
ssh "$host" "set -e; probe_rs=\$(nix build --no-link --print-out-paths nixpkgs#probe-rs-tools)/bin/probe-rs; \
  flock /tmp/air-gap-signer-board.lock sh -c \"\
    \$probe_rs download --chip $chip --disable-progressbars $remote && \
    \$probe_rs reset --chip $chip && \
    { timeout $attach \$probe_rs attach --chip $chip --no-location $remote || true; }\"; \
  rm -f $remote"
