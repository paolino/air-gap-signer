#!/usr/bin/env bash
# Flash and static RAM of each firmware image, from the ELF section sizes.
# flash  = .vector_table + .text + .rodata + .data (initial values)
# static = .data + .bss + .uninit (stack is measured on the board)
# Usage: sizes.sh <release directory>   (needs GNU size)
set -euo pipefail
dir=${1:?release directory}
printf '%-22s %10s %10s\n' image flash-bytes static-ram-bytes
for img in baseline sign-only phrase-to-signature cardano-keys-firmware; do
  size -A "$dir/$img" | awk -v img="$img" '
    $1==".vector_table"||$1==".text"||$1==".rodata" {f+=$2}
    $1==".data" {f+=$2; r+=$2}
    $1==".bss"||$1==".uninit" {r+=$2}
    END { if (f == 0) exit 1; printf "%-22s %10d %10d\n", img, f, r }'
done
