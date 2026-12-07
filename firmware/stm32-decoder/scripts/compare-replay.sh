#!/usr/bin/env bash
# Check the board's replay of the switch traces (`kit-replay`) against the
# host's transcript of the same traces through the same shared code:
#
# - every PASS1 line (the shared code on the M33) and every PASS2 line (the
#   demo's loops in real time, every page drawn) equals the host's line for
#   the same trace, milliseconds included, and both sides list the same
#   traces in the same order;
# - in real time no change was lost (lost=0, source_overflow=0);
# - each MASKED line (the sampler blind while a page is drawn) differs from
#   the host's: the drawing control can see a loss;
# - the PIN pair gives the same screens and report when plain, and different
#   ones with the screen leaking the last move or the changes logged;
# - a PIN trial that matched leaves no change in the queue or the source,
#   and the residue scan sees a queue still holding changes.
#
#   compare-replay.sh <report.log> [host transcript]
#
# Run at the repository root, in its nix shell; without a host transcript
# it runs `cargo run -p panel-input --example replay_transcript`. Exits
# non-zero on any difference, on an empty or truncated report, or on a
# control that failed. Prints the queue's deepest level, the slowest event
# and the stack.
set -euo pipefail

report=$1
host_given=${2:-}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "$*" >&2; exit 1; }

# probe-rs prefixes each RTT line with the host time ("12:31:27.688: ").
sed -E 's/^[0-9:.]+: //' "$report" | tr -d '\r' >"$tmp/report"
grep -qx REPLAY-DONE "$tmp/report" || fail "the report does not end with REPLAY-DONE"
if [ -n "$host_given" ]; then
  grep "^REPLAY " "$host_given" >"$tmp/host" || true
else
  cargo run --quiet --locked --release -p panel-input --features replay --example replay_transcript |
    grep "^REPLAY " >"$tmp/host" || true
fi
traces=$(grep -c '^REPLAY ' "$tmp/host" || true)
[ "$traces" -ge 20 ] || fail "the host transcript has $traces traces"

for pass in PASS1 PASS2; do
  sed -n "s/^$pass REPLAY /REPLAY /p" "$tmp/report" >"$tmp/$pass"
  if ! diff -u --label host "$tmp/host" --label "board $pass" "$tmp/$pass" >&2; then
    fail "DIFFERENT $pass"
  fi
done

# Nothing lost in real time.
stats=$(grep -c '^PASS2-STATS ' "$tmp/report" || true)
[ "$stats" -eq "$traces" ] || fail "$stats PASS2-STATS lines for $traces traces"
if grep -E '^PASS2-STATS ' "$tmp/report" | grep -vE ' lost=0 source_overflow=0 ' >&2; then
  fail "changes lost in real time"
fi

# The drawing control: every trace built to need the drawing, replayed with
# the sampler blind while drawing, differs from the host.
needing=$(grep -cE '^REPLAY [a-z]+ drawing-' "$tmp/host" || true)
masked=$(grep -cE '^MASKED REPLAY ' "$tmp/report" || true)
[ "$needing" -ge 3 ] && [ "$masked" -eq "$needing" ] ||
  fail "$masked masked replays for $needing traces that need the drawing"
while read -r line; do
  name=$(awk '{print $3}' <<<"$line")
  host=$(grep -E "^REPLAY [a-z]+ $name " "$tmp/host")
  [ "$line" != "$host" ] || fail "CONTROL FAILED: $name gave the host's result with the sampler blind while drawing"
  grep -qE "^DRAWTIME $name " "$tmp/report" || fail "no drawing times for $name"
done < <(sed -n 's/^MASKED REPLAY /REPLAY /p' "$tmp/report")

# The PIN pair. Within a block, every line but the two that carry the
# trace's name or cycle counts (its STATS and RESIDUE lines), the replay
# line without the trace's name: anything else printed during a PIN entry
# is compared too.
block() {
  awk -v v="$1" -v n="$2" '
    $1 == "SECRECY-BEGIN" && $2 == v && $3 == n { keep = 1; next }
    $1 == "SECRECY-END" && $2 == v && $3 == n { keep = 0 }
    keep && $1 == "SECRECY" { $4 = ""; print; next }
    keep && $1 != "SECRECY-STATS" && $1 != "RESIDUE" { print }
  ' "$tmp/report"
}
for v in plain screen-leak trace-log; do
  block "$v" secrecy-a >"$tmp/$v-a"
  block "$v" secrecy-b >"$tmp/$v-b"
  [ -s "$tmp/$v-a" ] && [ -s "$tmp/$v-b" ] || fail "no $v run of the PIN pair"
done
grep -q ' outcome=match ' "$tmp/plain-a" || fail "the PIN pair did not match"
if ! diff -u --label secrecy-a "$tmp/plain-a" --label secrecy-b "$tmp/plain-b" >&2; then
  fail "LEAK: two PINs with the same timing gave different screens or reports"
fi
for v in screen-leak trace-log; do
  ! cmp -s "$tmp/$v-a" "$tmp/$v-b" || fail "CONTROL FAILED: the $v run of the PIN pair could not be told apart"
done

# What a matched PIN trial leaves behind.
grep -E '^REPLAY pin .* outcome=match ' "$tmp/host" | awk '{print $3}' >"$tmp/matched"
[ -s "$tmp/matched" ] || fail "no PIN trace matched"
while read -r name; do
  grep -E "^RESIDUE $name " "$tmp/report" >"$tmp/residue" || fail "no RESIDUE line for $name"
  if grep -vE ' queue=0 source=0 ' "$tmp/residue" >&2; then
    fail "a matched PIN trial left changes behind: $name"
  fi
done <"$tmp/matched"
control=$(sed -n 's/^RESIDUE-CONTROL queue=\([0-9]*\)$/\1/p' "$tmp/report")
[ "${control:-0}" -gt 0 ] || fail "CONTROL FAILED: the residue scan saw nothing in a queue holding changes"
grep -qE '^RESIDUE-CLEARED queue=0 ' "$tmp/report" || fail "the queue was not cleared"

deepest=$(grep -oE ' queue_deepest=[0-9]+' "$tmp/report" | cut -d= -f2 | sort -n | tail -1)
event=$(grep -E '^PASS2-STATS ' "$tmp/report" | grep -oE ' slowest_event_cycles=[0-9]+' | cut -d= -f2 | sort -n | tail -1)
draw=$(grep -E '^PASS2-STATS ' "$tmp/report" | grep -oE ' slowest_draw_cycles=[0-9]+' | cut -d= -f2 | sort -n | tail -1)
crossings=$(grep -E '^PASS2-STATS ' "$tmp/report" | grep -oE ' tear_crossings=[0-9]+' | cut -d= -f2 | awk '{s += $1} END {print s + 0}')
[ "$crossings" -eq 0 ] || fail "$crossings tear crossings in real time"
echo "SAME $traces traces on both passes; masked $masked differ; PIN pair alike, both controls told apart"
echo "queue deepest $deepest; slowest event to its page $event cycles; slowest page $draw cycles; tear crossings $crossings"
grep -E '^PASS[12]-DONE ' "$tmp/report"
