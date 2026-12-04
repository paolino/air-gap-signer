#!/usr/bin/env bash
# Check that the board printed, for every input, exactly the review JSON
# the Raspberry Pi path produces: the built cardano_tx.wasm run by the
# signer's own sandbox. Exits non-zero on any difference.
#
#   compare-with-pi.sh <report.log> [cardano_tx.wasm]
#
# Run from the repository's nix shell, at the repository root.
set -euo pipefail

report=$1
wasm=${2:-target/wasm32-unknown-unknown/release/cardano_tx.wasm}
here=$(cd "$(dirname "$0")/.." && pwd)
fixtures=interpreters/cardano-tx/tests/fixtures

# The board's input order (firmware/src/main.rs).
inputs=(
  "$fixtures/0a0f9d4c3b15.cbor"
  "$fixtures/46581875a39e.cbor"
  "$fixtures/9d9da28fdba6.cbor"
  "$fixtures/f7f38dff538e.cbor"
  "$here/inputs/size-limit-16384.cbor"
  "$here/inputs/not-a-transaction.cbor"
)

pi=$(mktemp)
board=$(mktemp)
trap 'rm -f "$pi" "$board"' EXIT

cargo run --quiet --locked -p decoder-footprint-reference --bin pi-review-json -- \
  "$wasm" "${inputs[@]}" >"$pi"
# probe-rs prefixes each RTT line with the host time ("12:31:27.688: ").
sed -E 's/^[0-9:.]+: //' "$report" | tr -d '\r' | { grep -E '^(JSON|REFUSED) ' || true; } >"$board"

lines=$(wc -l <"$pi")
if [[ $lines -ne ${#inputs[@]} ]]; then
  echo "expected ${#inputs[@]} Pi results, got $lines" >&2
  exit 1
fi
if diff -u --label pi "$pi" --label board "$board"; then
  echo "IDENTICAL: $lines inputs, $(wc -c <"$pi") bytes of review output"
else
  echo "DIFFERENT" >&2
  exit 1
fi
