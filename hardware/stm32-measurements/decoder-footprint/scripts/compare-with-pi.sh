#!/usr/bin/env bash
# Check that the board printed, for every input, exactly the review JSON
# the Raspberry Pi path produces, or the same refusal with the same
# reason: the built cardano_tx.wasm run by the signer's own sandbox.
# Covers the ordinary inputs and the nested ones (HOSTILE-* lines).
# Exits non-zero on any difference.
#
#   compare-with-pi.sh <report.log> [cardano_tx.wasm]
#
# Run from the repository's nix shell, at the repository root.
set -euo pipefail

report=$1
wasm=${2:-target/wasm32-unknown-unknown/release/cardano_tx.wasm}
here=$(cd "$(dirname "$0")/.." && pwd)
fixtures=interpreters/cardano-tx/tests/fixtures

# The board's input order (firmware/src/main.rs): INPUTS, then HOSTILE.
inputs=(
  "$fixtures/0a0f9d4c3b15.cbor"
  "$fixtures/46581875a39e.cbor"
  "$fixtures/9d9da28fdba6.cbor"
  "$fixtures/f7f38dff538e.cbor"
  "$here/inputs/size-limit-16384.cbor"
  "$here/inputs/not-a-transaction.cbor"
  "$here/inputs/deep-datum-levels-250.cbor"
  "$here/inputs/deep-datum-levels-251.cbor"
  "$here/inputs/deep-metadata-levels-254.cbor"
  "$here/inputs/deep-metadata-levels-255.cbor"
  "$here/inputs/deep-native-levels-253.cbor"
  "$here/inputs/deep-native-levels-10001.cbor"
  "$here/inputs/deep-datum-2500.cbor"
  "$here/inputs/deep-metadata-2500.cbor"
  "$here/inputs/deep-metadata-6000.cbor"
  "$here/inputs/deep-datum-6000.cbor"
  "$here/inputs/deep-datum-16384.cbor"
  "$here/inputs/deep-metadata-16384.cbor"
  "$here/inputs/deep-datum-levels-251-tag-25.cbor"
  "$here/inputs/deep-datum-levels-251-tag-0.cbor"
  "$here/inputs/deep-reference-levels-249-tag-25.cbor"
  "$here/inputs/deep-reference-levels-251-tag-25.cbor"
  "$here/inputs/deep-reference-levels-9929-tag-25.cbor"
  "$here/inputs/deep-datum-6000-tag-25.cbor"
  "$here/inputs/deep-datum-16384-tag-25.cbor"
)

pi=$(mktemp)
board=$(mktemp)
trap 'rm -f "$pi" "$board"' EXIT

cargo run --quiet --locked -p decoder-footprint-reference --bin pi-review-json -- \
  "$wasm" "${inputs[@]}" >"$pi"
# probe-rs prefixes each RTT line with the host time ("12:31:27.688: ");
# the nested inputs' lines carry a HOSTILE- prefix.
sed -E 's/^[0-9:.]+: //' "$report" | tr -d '\r' |
  { grep -E '^(HOSTILE-)?(JSON|REFUSED) ' || true; } | sed -E 's/^HOSTILE-//' >"$board"

lines=$(wc -l <"$pi")
if [[ $lines -ne ${#inputs[@]} ]]; then
  echo "expected ${#inputs[@]} Pi results, got $lines" >&2
  exit 1
fi
if diff -u --label pi "$pi" --label board "$board"; then
  echo "IDENTICAL: $lines inputs ($(grep -c '^REFUSED' "$pi") refused), $(wc -c <"$pi") bytes of review output"
else
  echo "DIFFERENT" >&2
  exit 1
fi
