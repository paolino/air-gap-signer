#!/usr/bin/env bash
# Check the board's walks of the review model against the host's, input by
# input: the same steps, the same transcript length and the same digest of
# every screen of every scenario, and the same pages of the full walk where
# the board printed them. Every walk must report 0 allocations.
#
#   compare-walks.sh <report.log> [inputs list]
#
# Run at the repository root, in its nix shell. Exits non-zero on any
# difference, on a walk missing from either side, or on a report that ends
# before DONE. Prints the slowest event and the deepest stack measured.
set -euo pipefail

report=$1
list=${2:-firmware/stm32-decoder/inputs.txt}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# probe-rs prefixes each RTT line with the host time ("12:31:27.688: ").
sed -E 's/^[0-9:.]+: //' "$report" | tr -d '\r' >"$tmp/report"
grep -qx DONE "$tmp/report" || { echo "the report does not end with DONE" >&2; exit 1; }
cargo run --quiet --locked --release -p review-model --example walk_report -- "$list" >"$tmp/host"

# The board's walks, without its measurements; the host's at the same grids.
grep -E '^WALK ' "$tmp/report" | sed -E 's/ slowest_event_cycles=.*//' >"$tmp/board-walks"
grids=$(grep -oE 'grid=[0-9]+x[0-9]+' "$tmp/board-walks" | sort -u | paste -sd'|' -)
grep -E '^WALK ' "$tmp/host" | grep -E " refused$|${grids:-none}( |$)" >"$tmp/host-walks"
if ! diff -u --label host "$tmp/host-walks" --label board "$tmp/board-walks" >&2; then
  echo "DIFFERENT walks" >&2
  exit 1
fi

# The pages the board printed, against the host's for the same walks.
pages() { awk -v g="$grids" '/^PAGES-START /{keep = ($3 ~ "^(" g ")$")} keep{print} /^PAGES-END /{keep=0}' "$1"; }
pages "$tmp/report" >"$tmp/board-pages"
pages "$tmp/host" >"$tmp/host-pages"
if ! diff -q "$tmp/host-pages" "$tmp/board-pages" >/dev/null; then
  diff -u --label host "$tmp/host-pages" --label board "$tmp/board-pages" | head -40 >&2 || true
  echo "DIFFERENT pages" >&2
  exit 1
fi

if grep -E '^WALK .* allocations=' "$tmp/report" | grep -vq ' allocations=0$'; then
  grep -E '^WALK .* allocations=' "$tmp/report" | grep -v ' allocations=0$' >&2
  echo "ALLOCATED" >&2
  exit 1
fi

walks=$(grep -vc ' refused$' "$tmp/board-walks" || true)
refused=$(grep -c ' refused$' "$tmp/board-walks" || true)
steps=$(grep -oE ' steps=[0-9]+' "$tmp/board-walks" | cut -d= -f2 | awk '{s += $1} END {print s + 0}')
printed=$(grep -c '^PAGES-START ' "$tmp/board-pages" || true)
slowest=$(grep -oE 'slowest_event_cycles=[0-9]+' "$tmp/report" | cut -d= -f2 | sort -n | tail -1)
slowest_name=$(grep -E "slowest_event_cycles=$slowest " "$tmp/report" | head -1 | grep -oE 'name=[^ ]+')
stack=$(grep -E '^WALK ' "$tmp/report" | grep -oE 'stack_bytes=[0-9]+' | cut -d= -f2 | sort -n | tail -1)
echo "IDENTICAL: $walks walks ($steps steps) and the pages of $printed full walks, $refused inputs without a review; 0 allocations each; slowest event $slowest cycles ($slowest_name); deepest stack $stack bytes"
