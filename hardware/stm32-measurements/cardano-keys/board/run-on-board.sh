#!/usr/bin/env bash
# Flash and run the measurement firmware on the STM32H573I-DK attached to
# the board host, under the shared board lock, and print every RTT line
# prefixed with the board host's wall-clock time (seconds since the epoch).
#
# Ordinary flash writes of this firmware only: probe-rs erases the sectors
# it programs. No option bytes, product state, TrustZone or mass erase.
#
# The probe-rs process runs under `sudo -n`: on the board host the ST-LINK USB
# node is root-owned (mode 0664) and no udev rule grants the user access.
# Nothing on the host is reconfigured.
#
# Usage: run-on-board.sh <firmware ELF> [board host, default sesimbra]
set -euo pipefail

elf=${1:?firmware ELF}
host=${2:-sesimbra}
probe=0483:374e:003100173132511238363431
remote_dir=/tmp/cardano-keys-56

ssh "$host" "mkdir -p $remote_dir"
scp -q "$elf" "$host:$remote_dir/firmware.elf"
# shellcheck disable=SC2029
probe_rs=$(ssh "$host" "nix build --no-link --print-out-paths nixpkgs#probe-rs-tools")/bin/probe-rs
ssh "$host" "flock /tmp/air-gap-signer-board.lock \
  timeout 600 sudo -n $probe_rs run --chip STM32H573II --probe $probe $remote_dir/firmware.elf 2>&1 \
  | while IFS= read -r l; do printf '%s %s\n' \"\$(date +%s.%N)\" \"\$l\"; done; \
  exit \${PIPESTATUS[0]}"
