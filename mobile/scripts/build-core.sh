#!/usr/bin/env bash
# Build the Haskell core to public/ckeri-core.wasm. Run inside `nix shell path:mobile`.
set -euo pipefail
cd "$(dirname "$0")/../core"
wasm32-wasi-cabal update
wasm32-wasi-cabal build exe:ckeri-core
built=$(wasm32-wasi-cabal list-bin exe:ckeri-core)
wasm-opt -Oz --strip-debug "$built" -o ../public/ckeri-core.wasm
ls -l ../public/ckeri-core.wasm
