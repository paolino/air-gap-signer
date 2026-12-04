# Decoder firmware on the STM32H573

*Draft: plan only. The measurements and the comparison with the Raspberry
Pi are not done yet.*

The Cardano transaction decoder that the Raspberry Pi signer runs as a WASM
module, built from the same source into firmware for the STM32H573
controller, running on the STM32H573I-DK board, and printing the same
review output as the Pi for the same transaction
([issue 60](https://github.com/paolino/air-gap-signer/issues/60)). It
follows the measurement in
[Decoder footprint on the STM32H573](stm32-decoder-footprint.md).

## Plan

### Where it lives

`firmware/stm32-decoder/`: a crate with its own workspace, `Cargo.lock`,
`memory.x` and build directory, outside the repository's root workspace.
The `no_std` copies of pallas and `serde_json` it needs are substituted
there, so the host build and the Pi's WASM build keep the crates.io
versions. Cargo applies `[patch]` only at a workspace root, so the
substitution cannot live in a member of the root workspace without editing
the root manifest.

The decoder `interpreters/cardano-tx` is linked as it is, with its `std`
feature off and `alloc` on.

### The patched libraries

The `no_std` copies are produced by the footprint measurement's
`port/prepare-crates.sh` and its six patches
(`hardware/stm32-measurements/decoder-footprint/port/`), used unchanged:
crates.io archives checked against their SHA-256, a mechanical rewrite,
then the patches. Everything else is pinned by the firmware's own
`Cargo.lock`; the Rust toolchain by the repository's `flake.lock`.

### Build

`just build-stm32-decoder` prepares the copies, checks formatting, runs
clippy and builds the image; it is part of `just ci`, so a change that
breaks the port fails CI. `just stm32-decoder-on-board` flashes the board,
collects the report and compares it with the Pi.

### The firmware

- The decoder is called natively (`cardano_tx::describe`, then the JSON
  text), the work the WASM module's `interpret` does on the Pi.
- A first-fit heap (`embedded-alloc`), a panic handler, and a stack limit
  so an overflow faults rather than overwriting the heap.
- Transactions are compiled into the image for now (the USB input path is
  later work). Each is copied into one 16,384-byte receive buffer in RAM
  before decoding; a longer transaction is refused before decoding and the
  firmware goes on.
- The heap is sized from the largest heap use measured over the accepted
  inputs, with a 25 % margin. Nested Plutus data and metadata stay
  unbounded until the depth limit of
  [issue 59](https://github.com/paolino/air-gap-signer/issues/59) lands, so
  the sizing holds only for the inputs measured.

### Measurements

Per input, on the board at 64 MHz: cycles, deepest stack, heap peak and
high-water, output size. The image's flash and RAM sections. The cost of
the fixed hasher in the patched `serde_json`: a transaction whose asset
names all hash to the same slot, against one with the same number of
ordinary names.

### Identity with the Pi

For every decoder test fixture, the size-limit transaction and the two
nested transactions of about 1,040 levels, the board's review output
compared byte for byte with the Pi path's (`cardano_tx.wasm` in the
signer's sandbox), with the comparison shown able to fail. The Pi's module
rebuilt from this branch compared with the one built from `main`.
