#!/usr/bin/env bash
# Check what the board drew on the kit's display against the host's
# rendering, input by input: the controller's start-up registers, the
# read-back controls, and for each input the digest of every screen read
# back from the controller's memory against the digest of the same screens
# drawn on the host by review_display::draw_band. Every screen must have
# read back with 0 mismatches, 0 characters dropped, 0 allocations, and
# been written ahead of the panel's refresh (0 crossings).
#
#   compare-draws.sh <report.log> [inputs list]
#
# Run at the repository root, in its nix shell. Exits non-zero on any
# difference, on a draw missing from either side, or on a report that ends
# before DONE. Prints the screens checked, the slowest page drawn and the
# slowest press with its drawing.
set -euo pipefail

report=$1
list=${2:-firmware/stm32-decoder/inputs.txt}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "$*" >&2; exit 1; }

# probe-rs prefixes each RTT line with the host time ("12:31:27.688: ").
sed -E 's/^[0-9:.]+: //' "$report" | tr -d '\r' >"$tmp/report"
grep -qx DONE "$tmp/report" || fail "the report does not end with DONE"

# The controller's start-up state.
grep -qE '^REFRESH te_rise=' "$tmp/report" || fail "no REFRESH line: the tearing signal was not measured"
lcd=$(grep -E '^LCD ' "$tmp/report") || fail "no LCD line"
for field in id power access format image; do
  got=$(grep -oE " $field=0x[0-9a-f]+" <<<"$lcd" | cut -d= -f2)
  want=$(grep -oE " expected_$field=0x[0-9a-f]+" <<<"$lcd" | cut -d= -f2)
  [[ -n $got && $got == "$want" ]] || fail "LCD $field is ${got:-missing}, expected $want"
done

# The instrument: every value back, at both read timings; a page equal; a
# changed pixel found where it was changed; a band left out found in
# exactly its rows.
control() { grep -E "^CONTROL $1 " "$tmp/report" || fail "no CONTROL $1 line"; }
for c in colours slow-read page; do
  control "$c" | grep -q ' mismatches=0 ' || fail "CONTROL $c: $(control "$c")"
done
control 'changed-pixel x=100 y=100' | grep -q ' mismatches=1 rows=100..100 first_x=100 first_y=100 ' ||
  fail "CONTROL changed-pixel: $(control 'changed-pixel')"
control 'missing-band rows=216..239' | grep -q ' mismatches=5760 rows=216..239 ' ||
  fail "CONTROL missing-band: $(control 'missing-band')"
control after-row-239 | grep -qE ' tear_crossings=0 .* no_signal=false' ||
  fail "CONTROL after-row-239: $(control after-row-239)"
control at-rise | grep -qE ' tear_crossings=[1-9][0-9]* .* no_signal=false' ||
  fail "CONTROL at-rise: $(control at-rise)"
control late | grep -qE ' tear_crossings=[1-9][0-9]* .* no_signal=false' ||
  fail "CONTROL late: $(control late)"

# The screens: the board's digests of what it read back, the host's of
# what it drew.
cargo run --quiet --locked --release -p review-display --example draw_report -- "$list" >"$tmp/host"
grep -E '^DRAW ' "$tmp/report" | sed -E 's/ mismatches=.*//' >"$tmp/board-draws"
grep -E '^DRAW ' "$tmp/host" >"$tmp/host-draws"
if ! diff -u --label host "$tmp/host-draws" --label board "$tmp/board-draws" >&2; then
  fail "DIFFERENT draws"
fi
if grep -E '^DRAW .* mismatches=' "$tmp/report" |
  grep -vE ' mismatches=0 dropped=0 .* tear_crossings=0 .* no_signal=0 .* allocations=0 first=none$' >&2; then
  fail "MISMATCHED, DROPPED, TORN OR ALLOCATED"
fi

draws=$(grep -vc ' refused$' "$tmp/board-draws" || true)
screens=$(grep -oE ' screens=[0-9]+' "$tmp/board-draws" | cut -d= -f2 | awk '{s += $1} END {print s + 0}')
most() { grep -oE "$1=[0-9]+" "$tmp/report" | cut -d= -f2 | sort -n | tail -1; }
draw=$(most slowest_draw_cycles)
press=$(most slowest_press_and_draw_cycles)
margin=$(grep -E '^DRAW ' "$tmp/report" | grep -oE 'tear_min_margin_rows=-?[0-9]+' | cut -d= -f2 | sort -n | head -1)
stack=$(grep -E '^DRAW ' "$tmp/report" | grep -oE 'stack_bytes=[0-9]+' | cut -d= -f2 | sort -n | tail -1)
echo "IDENTICAL: $draws inputs, $screens screens read back from the controller equal to the host's drawing; slowest page drawn $draw cycles; slowest press with its drawing $press cycles; no page torn, smallest margin $margin rows; deepest stack $stack bytes"
