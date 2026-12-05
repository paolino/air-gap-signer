#!/usr/bin/env bash
# Check the board's report against the Raspberry Pi path, input by input,
# for every transaction in inputs.txt, by the expectation listed there:
#
#   same-as-pi      the board's JSON or REFUSED line equals, byte for byte,
#                   what the Pi path prints: cardano_tx.wasm run in the
#                   signer's own sandbox (pi-review-json);
#   at-limit        as same-as-pi, and the Pi shows a review (nested 256
#                   levels, the limit);
#   over-limit      as same-as-pi, and the Pi refuses with `the transaction
#                   nests deeper than 256 levels`;
#   pi-out-of-fuel  the Pi path refuses because its sandbox ran out of fuel
#                   (that error, not another), and the board shows a whole
#                   review: valid JSON of exactly the length it measured;
#   too-large       the board refuses for size, having allocated nothing.
#
# Exits non-zero on any departure, on a report that lacks a result for some
# input, or that ends before DONE.
#
#   compare-with-pi.sh <report.log> [cardano_tx.wasm]
#
# Run at the repository root, in its nix shell, after `just build-wasm`.
set -euo pipefail

report=$1
wasm=${2:-target/wasm32-unknown-unknown/release/cardano_tx.wasm}
list=firmware/stm32-decoder/inputs.txt

names=() paths=() expect=()
while read -r name path expectation; do
  [[ -z $name || $name == \#* ]] && continue
  names+=("$name") paths+=("$path") expect+=("$expectation")
done <"$list"
if [[ ${#names[@]} -eq 0 ]]; then
  echo "no input listed in $list" >&2
  exit 1
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# probe-rs prefixes each RTT line with the host time ("12:31:27.688: ").
sed -E 's/^[0-9:.]+: //' "$report" | tr -d '\r' >"$tmp/report"
grep -qx DONE "$tmp/report" || { echo "the report does not end with DONE" >&2; exit 1; }
grep -E '^(JSON|REFUSED) ' "$tmp/report" >"$tmp/board" || true
cargo run --quiet --locked -p decoder-footprint-reference --bin pi-review-json -- \
  "$wasm" "${paths[@]}" >"$tmp/pi" 2>"$tmp/pi.err"
# The Pi tool writes each refusal's reason to stderr, starting `<name>: `
# and running over several lines: one file per input.
mkdir "$tmp/reason"
awk -v dir="$tmp/reason" -v names="${names[*]}" '
  BEGIN { n = split(names, list, " "); for (i = 1; i <= n; i++) known[list[i]] = 1 }
  { split($0, head, ": "); if (head[1] in known) current = head[1] }
  current != "" { print > (dir "/" current) }
' "$tmp/pi.err"
mapfile -t board <"$tmp/board"
mapfile -t pi <"$tmp/pi"

if [[ ${#board[@]} -ne ${#names[@]} || ${#pi[@]} -ne ${#names[@]} ]]; then
  echo "inputs listed: ${#names[@]}, board results: ${#board[@]}, Pi results: ${#pi[@]}" >&2
  exit 1
fi

failed=0 same=0 same_bytes=0
for i in "${!names[@]}"; do
  n=${names[$i]} b=${board[$i]} p=${pi[$i]}
  case ${expect[$i]} in
    same-as-pi | at-limit | over-limit)
      case ${expect[$i]} in
        at-limit) wanted="JSON name=$n " ;;
        over-limit) wanted="REFUSED name=$n the transaction nests deeper than 256 levels" ;;
        *) wanted= ;;
      esac
      if [[ ${expect[$i]} == at-limit && $p != "$wanted"* ]] \
        || [[ ${expect[$i]} == over-limit && $p != "$wanted" ]]; then
        echo "UNEXPECTED $n (${expect[$i]}): the Pi printed '${p:0:80}'" >&2
        failed=1
      elif [[ $b == "$p" ]]; then
        same=$((same + 1)) same_bytes=$((same_bytes + ${#p} + 1))
      else
        echo "DIFFERENT $n" >&2
        diff -u --label "pi $n" <(printf '%s\n' "$p") --label "board $n" <(printf '%s\n' "$b") >&2 || true
        failed=1
      fi
      ;;
    pi-out-of-fuel)
      review=${b#"JSON name=$n "}
      measured=$(grep -E "^MEASURE name=$n " "$tmp/report" | sed -E 's/.* output_bytes=([0-9]+) .*/\1/')
      length=$(printf '%s' "$review" | wc -c)
      if [[ $p != "REFUSED name=$n" ]]; then
        echo "UNEXPECTED $n: the Pi did not refuse: '${p:0:60}'" >&2
        failed=1
      elif ! grep -q 'all fuel consumed by WebAssembly' "$tmp/reason/$n" 2>/dev/null; then
        echo "UNEXPECTED $n: the Pi refused, not for fuel: $(head -c 200 "$tmp/reason/$n" 2>/dev/null)" >&2
        failed=1
      elif [[ $b != "JSON name=$n "* ]] || [[ $length != "$measured" ]] \
        || ! printf '%s' "$review" | python3 -c 'import json, sys; json.load(sys.stdin)' 2>/dev/null; then
        echo "UNEXPECTED $n: the board's review is not whole JSON of its measured ${measured:-?} bytes ($length bytes)" >&2
        failed=1
      else
        echo "PI-OUT-OF-FUEL $n: the Pi runs out of fuel, the board shows a $length-byte review"
      fi
      ;;
    too-large)
      allocations=$(grep -E "^MEASURE name=$n " "$tmp/report" | sed -E 's/.* allocations=([0-9]+).*/\1/')
      if [[ $b == "REFUSED name=$n reason=too-large" && $allocations == 0 ]]; then
        echo "TOO-LARGE $n: refused by the board before decoding (0 allocations); the Pi ${p%% *}"
      else
        echo "UNEXPECTED $n: board '${b:0:60}', allocations '$allocations'" >&2
        failed=1
      fi
      ;;
    *)
      echo "unknown expectation '${expect[$i]}' for $n" >&2
      failed=1
      ;;
  esac
  read -r _ field _ <<<"$b"
  [[ $field == "name=$n" ]] || { echo "board result $i is not for $n: '${b:0:60}'" >&2; failed=1; }
done

if [[ $failed -ne 0 ]]; then
  echo "DIFFERENT" >&2
  exit 1
fi
echo "IDENTICAL: $same inputs, $same_bytes bytes of review output"
