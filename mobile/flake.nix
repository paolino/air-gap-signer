{
  description = "Toolchain for the ckeri WebAssembly core";
  inputs.ghc-wasm.url =
    "git+https://gitlab.haskell.org/haskell-wasm/ghc-wasm-meta.git";
  # The compiler, cabal, wasm-opt and wasm-tools for wasm32-wasi.
  outputs = { ghc-wasm, ... }: {
    packages = builtins.mapAttrs (_: p: { default = p.all_9_12; }) ghc-wasm.packages;
  };
}
