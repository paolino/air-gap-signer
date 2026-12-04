#!/usr/bin/env bash
# Check the board's report against the Raspberry Pi path, input by input,
# for every transaction in inputs.txt, by the expectation listed there:
#
#   same-as-pi      the board's JSON or REFUSED line equals, byte for byte,
#                   what the Pi path prints: cardano_tx.wasm run in the
#                   signer's own sandbox (pi-review-json);
#   pi-out-of-fuel  the Pi path refuses, the board shows a review;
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
  "$wasm" "${paths[@]}" >"$tmp/pi" 2>/dev/null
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
    same-as-pi)
      if [[ $b == "$p" ]]; then
        same=$((same + 1)) same_bytes=$((same_bytes + ${#p} + 1))
      else
        echo "DIFFERENT $n" >&2
        diff -u --label "pi $n" <(printf '%s\n' "$p") --label "board $n" <(printf '%s\n' "$b") >&2 || true
        failed=1
      fi
      ;;
    pi-out-of-fuel)
      if [[ $p == "REFUSED name=$n" && $b == "JSON name=$n "* ]]; then
        echo "PI-OUT-OF-FUEL $n: the Pi refuses, the board shows ${#b} bytes"
      else
        echo "UNEXPECTED $n: pi '${p:0:60}', board '${b:0:60}'" >&2
        failed=1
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
