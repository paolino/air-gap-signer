#!/usr/bin/env bash
# Flash taken by the measurement firmware, with and without the decoder
# and at three optimisation levels, from the linked images' section
# headers (llvm-size). Run from the repository's nix shell after
# port/prepare-crates.sh.
#
#   flash-size.sh
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
cd "$here/firmware"

build() { # <label> <opt-level> [cargo args...]
  local label=$1 opt=$2
  shift 2
  local dir=target/size-$label
  CARGO_PROFILE_RELEASE_OPT_LEVEL=$opt cargo build --quiet --release --target-dir "$dir" "$@" 2>/dev/null
  local elf=$dir/thumbv8m.main-none-eabihf/release/decoder-footprint-firmware
  nix shell --quiet nixpkgs#llvm -c llvm-size -A "$elf" | awk -v label="$label" -v opt="$opt" '
    $1 == ".vector_table" || $1 == ".text" || $1 == ".rodata" || $1 == ".data" { s[$1] = $2 }
    $1 == ".bss" { bss = $2 }
    END {
      flash = s[".vector_table"] + s[".text"] + s[".rodata"] + s[".data"]
      printf "%-22s opt-level=%s vector_table=%d text=%d rodata=%d data=%d flash_total=%d bss=%d\n",
        label, opt, s[".vector_table"], s[".text"], s[".rodata"], s[".data"], flash, bss
    }'
}

build with-decoder s
build with-decoder-z z
build with-decoder-3 3
build without-decoder s --features without-decoder
