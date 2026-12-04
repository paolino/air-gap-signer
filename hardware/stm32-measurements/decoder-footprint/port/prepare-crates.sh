#!/usr/bin/env bash
# Produce the no_std copies of pallas 1.4.0 and serde_json 1.0.149 that
# the firmware links, under port/crates/ (generated, not committed).
#
# Each copy starts from the crates.io archive pinned below (the same
# versions and checksums as the root Cargo.lock) and is changed in two
# steps:
#   1. pallas only, a mechanical rewrite of every source file: the crate
#      root becomes `#![no_std]` with `extern crate alloc`; every `std::`
#      path is sent to a module (`__std`) re-exporting the same items
#      from `core` and `alloc`; every file imports the alloc prelude
#      (Vec, String, Box, ToString, ToOwned, vec!, format!) that `std`
#      supplied implicitly;
#   2. the hand-written patches/<crate>.patch: dependency features
#      without `std`, and the few places the rewrite cannot reach.
#
# Run from the repository's nix shell: `nix develop -c <this script>`.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../.." && pwd)
out=$here/crates

# crate-version and the sha256 of its crates.io archive (from Cargo.lock)
pinned=(
  "pallas-codec-1.4.0 02127db5290c42ea6f6138896acf6196c8a6783d9d26dfe6870fd5ea0ce31440"
  "pallas-crypto-1.4.0 02480d918380d37a4e21c1d84c984f79bdc5e439f1de97ee1e08f1451b26f1c5"
  "pallas-addresses-1.4.0 7da690b8fc6776782e0a0b069cddcebed114807e7373b46620f6d8e899cd2ee5"
  "pallas-primitives-1.4.0 dd1f296363961ee9e62a0979ee03d425aae8247d54705dc5efe07a4e06c11aa4"
  "pallas-traverse-1.4.0 bbb8352327793e8f6d614b3026a9de6bbc2f6bf0ecbf236f2fcf9ef8a4aafc12"
  "serde_json-1.0.149 83fc039473c5595ace860d8c4fafa220ff474b3fc6bfdb4293327f1a37e94d86"
)

std_shim='
#[doc(hidden)]
pub mod __std {
    pub use alloc::{borrow, boxed, collections, fmt, format, rc, slice, str, string, sync, vec};
    pub use core::{
        any, array, cell, char, clone, cmp, convert, default, error, hash, hint, iter, marker,
        mem, num, ops, option, ptr, result,
    };
}
#[doc(hidden)]
pub mod __prelude {
    pub use alloc::{
        borrow::ToOwned,
        boxed::Box,
        format,
        string::{String, ToString},
        vec,
        vec::Vec,
    };
}'

rewrite() {
  local file=$1 is_root=$2
  sed -E -i 's/(^|[^A-Za-z0-9_:])std::/\1crate::__std::/g' "$file"
  awk -v root="$is_root" -v shim="$std_shim" '
    BEGIN { header = 1; inblock = 0; if (root) print "#![no_std]" }
    header && inblock { if ($0 ~ /\*\//) inblock = 0; print; next }
    header && /^\/\*!/ { if ($0 !~ /\*\//) inblock = 1; print; next }
    header && !($0 ~ /^\/\/!/ || $0 ~ /^#!\[/ || $0 ~ /^[[:space:]]*$/) {
      header = 0
      if (root) { print "extern crate alloc;"; print shim }
      print "#[allow(unused_imports)]"
      print "use crate::__prelude::*;"
    }
    { print }
  ' "$file" >"$file.new"
  mv "$file.new" "$file"
}

# Download the pinned archives into cargo's cache.
cargo fetch --locked --manifest-path "$repo/Cargo.toml" >/dev/null
cache=$(echo "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/index.crates.io-*)

rm -rf "$out"
mkdir -p "$out"
for entry in "${pinned[@]}"; do
  read -r crate sum <<<"$entry"
  archive=$cache/$crate.crate
  echo "$sum  $archive" | sha256sum --check --quiet
  tar -xzf "$archive" -C "$out"
  name=${crate%-*}
  if [[ $name == pallas-* ]]; then
    find "$out/$crate/src" -name '*.rs' -print0 | while IFS= read -r -d '' f; do
      if [[ $f == "$out/$crate/src/lib.rs" ]]; then rewrite "$f" 1; else rewrite "$f" 0; fi
    done
  fi
  patch --quiet --forward -p1 -d "$out/$crate" <"$here/patches/$name.patch"
done

echo "no_std crates ready in $out"
