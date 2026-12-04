# Decoder firmware on the STM32H573

The Cardano transaction decoder that the Raspberry Pi signer runs as a WASM
module, built from the same source into firmware for the STM32H573
controller, running on the STM32H573I-DK board
([issue 60](https://github.com/paolino/air-gap-signer/issues/60)). It
follows the measurement in
[Decoder footprint on the STM32H573](stm32-decoder-footprint.md).

## Result

- **Same review as the Pi.** For every decoder test fixture, the
  size-limit transaction, the two nested transactions of about 1,040
  levels, and two transactions of 1,125 asset names, the board prints the
  Pi path's review output byte for byte: 10 inputs, 81,763 bytes of review
  output identical on board run 4.
- **Size limit.** A transaction longer than 16,384 bytes is refused before
  decoding, with nothing allocated, and the firmware goes on.
- **Resources** (64 MHz, instruction cache on): flash 468,036 bytes (22 %,
  of which 121,560 are the compiled-in test transactions), heap 576 KiB,
  stack 44,936 bytes; the size-limit transaction of the footprint report
  takes 104 ms, the largest heap of the test set is 541,336 bytes.
- **Not every transaction under the size limit fits the board.** Heap use
  grows with the number of assets, about 160 bytes each, and 16,384 bytes
  can carry more than 5,000. One output with many one-byte asset names is
  decoded at 11,000 bytes (3,483 assets) and stops the firmware with an
  allocation failure at 11,999 bytes (3,805 assets). The nesting limit of
  [issue 59](https://github.com/paolino/air-gap-signer/issues/59) does not
  bound this; tracked as
  [issue 64](https://github.com/paolino/air-gap-signer/issues/64). See
  [Heap](#heap).
- **The fixed hasher costs up to 18 times the time.** 2,710 asset names
  whose review keys all collide in the patched `serde_json` map take
  5.25 s against 0.29 s for 2,710 ordinary names: see
  [The fixed hasher](#the-fixed-hasher).
- **The two signers disagree on transactions with many assets.** The Pi's
  sandbox runs out of fuel and refuses one output with 1,411 asset names
  (10,000 bytes) or more, and even 1,882 one-byte names (5,999 bytes);
  the board shows them. Above 16,384 bytes the board refuses and the Pi
  shows.

## What the firmware is

`firmware/stm32-decoder/` is a bare-metal program (cortex-m-rt, no
operating system) that links `interpreters/cardano-tx` with its `std`
feature off and `alloc` on, and calls it natively: `cardano_tx::describe`
on the transaction, then the JSON text, the same work the WASM module's
`interpret` does on the Pi. There is no WASM interpreter on the board.

- **Input.** Transactions are compiled into the image for now, from the
  list in `inputs.txt`; the USB input path is later work. Each one is
  copied into a single 16,384-byte receive buffer in RAM, where a USB
  transfer would put it, and decoded there.
- **Size limit.** 16,384 bytes, Cardano mainnet's `maxTxSize` (see the
  footprint report). A longer transaction does not fit the buffer and is
  refused (`REFUSED name=<n> reason=too-large`) before the decoder runs.
- **Memory.** First-fit heap (`embedded-alloc` `LlffHeap`) of 576 KiB;
  the stack takes the rest of the 640 KiB, with the stack limit register
  set so an overflow faults instead of overwriting the heap. The linker
  refuses an image that leaves the stack less than 40 KiB
  (`memory.x`; a 600 KiB heap fails to link with that message).
- **Report.** Over the debug probe's RTT channel: chip identity and clock,
  then per transaction its cost and its review line, printed exactly as
  the Pi path's review tool prints it. A panic or a fault prints its cause
  and ends the run.
- **Its own workspace.** The crate has its own `Cargo.lock` and build
  directory, outside the repository's workspace: it substitutes `no_std`
  copies of pallas and `serde_json`, and cargo applies such substitutions
  only at a workspace root, so the host build and the Pi's WASM build keep
  the crates.io versions.

## Build, flash, compare

In the repository's nix shell (it has the Cortex-M33 target):

```sh
# no_std copies of pallas and serde_json, formatting, clippy, the image
just build-stm32-decoder

# flash and run on the board (BOARD_HOST, default sesimbra), then compare
# the report with the Pi path, input by input
just stm32-decoder-on-board report.log
```

`build-stm32-decoder` is part of `just ci`, so CI builds the port and the
firmware and a change that breaks either fails the pipeline.
`stm32-decoder-on-board` uses the footprint measurement's
`scripts/run-on-board.sh`: probe-rs 0.32.0 run as the user, holding
`/tmp/air-gap-signer-board.lock` on the board's host, writing only the
flash pages of the image (no option bytes, protection, TrustZone or full
erase).

The comparison, `firmware/stm32-decoder/scripts/compare-with-pi.sh`,
reads the same `inputs.txt` the firmware is built from and checks each
transaction by the expectation listed there:

| Expectation | Check |
|---|---|
| `same-as-pi` | the board's `JSON` or `REFUSED` line equals the Pi path's (`cardano_tx.wasm` in the signer's sandbox, through `pi-review-json`), byte for byte |
| `pi-out-of-fuel` | the Pi path refuses with its sandbox's fuel error (any other reason fails), and the board's review is valid JSON of exactly the length the board measured for it |
| `too-large` | the board refuses for size, with 0 allocations |

It fails if the report does not reach `DONE`, if the number of results
differs from the number of inputs, or if a result is not for the input in
its position.

Measurements of transactions expected to stop the firmware use their own
list: `STM32_DECODER_INPUTS=inputs-heap-ladder.txt cargo build --release`
in `firmware/stm32-decoder`, then `run-on-board.sh`.

The generated inputs come from `firmware/stm32-decoder/tools/asset_names_tx.rs`
(plain `rustc -O --edition 2021`; `asset_names_tx colliding 5 16384 out.cbor`,
`distinct 4 16384`, `most-assets 11000`, ...) and the footprint
measurement's `size-limit-tx` (`over-size-16385`, at 16,385 bytes); both
regenerate the committed files byte for byte.

## The patched libraries

`hardware/stm32-measurements/decoder-footprint/port/prepare-crates.sh`,
used unchanged, extracts pallas-codec, pallas-crypto, pallas-addresses,
pallas-primitives and pallas-traverse 1.4.0 and `serde_json` 1.0.149 from
their crates.io archives, checks each archive's SHA-256 (the sums the
root `Cargo.lock` pins), and changes them in two steps. Everything else
the firmware uses is pinned by `firmware/stm32-decoder/Cargo.lock`, which
has the same versions as the footprint measurement's; the Rust toolchain
(rustc 1.100.0) by the repository's `flake.lock`.

| Change | What | Why | Behaviour | Evidence |
|---|---|---|---|---|
| mechanical rewrite, the five pallas crates | crate root `#![no_std]` with `extern crate alloc`; every `std::` path sent to a module re-exporting the same items from `core` and `alloc`; every file imports `Vec`, `String`, `Box`, `ToString`, `ToOwned`, `vec!`, `format!` | upstream pallas 1.4 does not build without `std` | none: the same items under other paths | the image builds; identity below |
| `pallas-codec.patch` | dependencies without `std` (`minicbor` with `alloc`, `hex`, `serde`, `thiserror`); `HashMap` ↔ `KeyValuePairs` conversions removed; `SkipCbor` no longer prints the skipped type | `HashMap` and `println!` need `std` | removed API, used neither by pallas nor by the decoder; decoding unchanged | identity below |
| `pallas-crypto.patch` | dependencies without `std` | as above | none | identity below |
| `pallas-addresses.patch` | dependencies without `std` (`bech32` with `alloc`); a minimal `Cursor` replaces `std::io::Cursor` in the variable-length integer reader of pointer addresses | `std::io` is not in `core` or `alloc` | equivalent on success; after a failed read `std` moves the position to the end, the new cursor leaves it, and no caller reads it after a failure | the crate's tests on the patched copy: 20 passed; with the cursor deliberately off by one, 13 of 20 fail (rerun for this report) |
| `pallas-primitives.patch` | default feature `json` off; dependencies without `std` | `json` pulls `serde_json` with `std` | removed API (conversions to `serde_json` values), unused by the decoder | identity below |
| `pallas-traverse.patch` | dependencies without `std` (`itertools` with `use_alloc`); `consumes()` de-duplicates inputs with a vector instead of a `HashSet` | `HashSet` needs `std` | same result, first occurrence kept, quadratic in the number of inputs; the decoder never calls `consumes()` | not exercised: the crate's own tests need block files its package does not ship |
| `serde_json.patch` | `preserve_order` (keys in insertion order) without `std`; its map hashes keys with FNV-1a, a fixed hasher, instead of a randomly seeded one | `std`'s seeded hasher is not available | output order unchanged; lookups can be flooded with colliding keys | identity below; flooding measured in [The fixed hasher](#the-fixed-hasher) |

The identity check is evidence for the code paths its inputs exercise:
Shelley and Byron addresses (a Byron output in `f7f38dff538e`), assets,
minting, inline datums, collateral, reference inputs and required signers,
nested datums and metadata (metadata is decoded, not shown), and one output
with 1,125 asset names. No input carries certificates, withdrawals, a datum
hash, a reference script or a validity start, so those review fields are
not compared.

## Identity with the Pi

`compare-with-pi.sh` on the report of board run 4 (the run itself went
through `just stm32-decoder-on-board`):

```
PI-OUT-OF-FUEL distinct-5-byte-names-16384: the Pi runs out of fuel, the board shows a 39786-byte review
PI-OUT-OF-FUEL colliding-5-byte-names-16384: the Pi runs out of fuel, the board shows a 39786-byte review
PI-OUT-OF-FUEL distinct-4-byte-names-16383: the Pi runs out of fuel, the board shows a 40945-byte review
PI-OUT-OF-FUEL colliding-4-byte-names-16383: the Pi runs out of fuel, the board shows a 40945-byte review
TOO-LARGE over-size-16385: refused by the board before decoding (0 allocations); the Pi JSON
IDENTICAL: 10 inputs, 81763 bytes of review output
```

| Input | Bytes | Pi | Board |
|---|---:|---|---|
| `0a0f9d4c3b15` | 1,492 | shown | shown, identical |
| `46581875a39e` | 272 | shown | shown, identical |
| `9d9da28fdba6` | 193 | shown | shown, identical |
| `f7f38dff538e` | 287 | shown | shown, identical |
| `size-limit-16384` | 16,384 | shown | shown, identical |
| `not-a-transaction` | 17 | refused | refused, identical line |
| `deep-datum-2500` | 2,500 | shown | shown, identical |
| `deep-metadata-2500` | 2,500 | shown | shown, identical |
| `distinct-5-byte-names-7998` | 7,998 | shown | shown, identical |
| `colliding-5-byte-names-7998` | 7,998 | shown | shown, identical |
| `distinct-5-byte-names-16384` | 16,384 | refused: out of fuel | shown |
| `colliding-5-byte-names-16384` | 16,384 | refused: out of fuel | shown |
| `distinct-4-byte-names-16383` | 16,383 | refused: out of fuel | shown |
| `colliding-4-byte-names-16383` | 16,383 | refused: out of fuel | shown |
| `over-size-16385` | 16,385 | shown | refused for size, nothing allocated |

The comparison can fail. Each change below was made to a copy of the
board's run 4 report, or to an input, and the script run again:

| Change | Result |
|---|---|
| one byte of the board's output: fee `0.327115` to `0.327116` (the four inputs derived from `0a0f9d4c3b15`) | `DIFFERENT`, exit 1, the diff shows the lines |
| one board result removed (`46581875a39e`) | `inputs listed: 15, board results: 14`, exit 1 |
| the size-refused input reported with 5 allocations | `UNEXPECTED over-size-16385`, exit 1 |
| report cut before `DONE` | `the report does not end with DONE`, exit 1 |
| one byte of an input: `9d9da28fdba6` fee 700,000 to 700,001 lovelace, restored afterwards and its hash checked | `DIFFERENT`, exit 1 |
| the board's review of `colliding-4-byte-names-16383` replaced by the word `invalid`, its measurement kept | `UNEXPECTED ... not whole JSON of its measured 40945 bytes (7 bytes)`, exit 1 |
| the same review with its last character `}` changed to `x`: same length, not JSON | `UNEXPECTED ... (40945 bytes)`, exit 1 |
| `colliding-4-byte-names-16383.cbor` emptied, restored afterwards and its hash checked: the Pi refuses it with `NullPointer` | `UNEXPECTED ... the Pi refused, not for fuel: ... NullPointer`, exit 1 |
| nothing changed | `IDENTICAL: 10 inputs, 81763 bytes`, exit 0 |

The Pi path's reasons, from the reference tool's error output: `wasm trap:
all fuel consumed by WebAssembly` for `distinct-5-byte-names-16384`,
`colliding-4-byte-names-16383` and `most-assets-5999`; `NullPointer` (the
module returned no review) for `not-a-transaction`.

**The Pi's module is unchanged.** `cardano_tx.wasm` built from this branch
and from `main` (0d44d71, in a clean copy) both have SHA-256
`987c7ad3b9c31add14ec1eb9f83c484a4a676836939499aa628231c4df67ad44`, the
value the footprint report recorded. No file of the decoder or of the Pi
build changed. Control: the same build with one character of
`interpreters/cardano-tx` changed (`ADA` to `ADa`) gives `836eee90…`.

## Measurements

Board run 4, image `e30abceb…0a35b62` built by `just build-stm32-decoder`
from commit `c3ce3c1` (the image built from the repaired head is byte for
byte the same: only comments, scripts and this page changed). Read from the chip: `DBGMCU_IDCODE` `0x10076484`,
2,048 KiB of flash. The firmware switches the internal oscillator to
64 MHz and turns the instruction cache on (voltage scale and 3 flash wait
states unchanged), then spins 256 million cycles between two report
lines: the host's timestamps put them 3.97 s apart, 64.4 MHz (run 1:
3.96 s). The host's timestamps around the longest decode, 5.31 s, agree
with its cycle count, 5.25 s, so the 32-bit counter did not wrap.

Per transaction: cycles from the processor's cycle counter around the
call; stack as the deepest word overwritten below a painted stack (a known
4,096-byte frame measures 4,128 bytes; the method cannot see less than its
256-byte margin, so 256 means "under 256"); heap as the bytes held at
once, the same with the allocator's headers, and the highest heap address
reached, holes included, which is what the first-fit heap needs (a known
10,000-byte block measures 10,000 on all three). After each transaction
the heap is back to 0 bytes held. The receive buffer is outside the heap.

| Transaction | Input | Review | Cycles | Time | Stack | Heap peak | Allocator peak | Heap high-water | Allocations |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `0a0f9d4c3b15` | 1,492 | 1,986 | 372,124 | 5.81 ms | 11,424 | 13,090 | 13,196 | 13,408 | 252 |
| `46581875a39e` | 272 | 423 | 106,628 | 1.67 ms | 10,624 | 3,495 | 3,540 | 3,576 | 75 |
| `9d9da28fdba6` | 193 | 226 | 64,951 | 1.01 ms | 10,784 | 2,979 | 3,008 | 3,096 | 51 |
| `f7f38dff538e` | 287 | 422 | 173,291 | 2.71 ms | 10,624 | 3,513 | 3,556 | 3,605 | 84 |
| `size-limit-16384` | 16,384 | 33,604 | 6,626,095 | 104 ms | 11,424 | 219,825 | 221,472 | 320,024 | 3,753 |
| `not-a-transaction` | 17 | refused | 7,185 | 0.11 ms | 5,960 | 196 | 200 | 200 | 7 |
| `deep-datum-2500` (1,041 levels) | 2,500 | 3,987 | 2,736,955 | 42.8 ms | 31,912 | 297,849 | 297,852 | 297,960 | 2,341 |
| `deep-metadata-2500` (1,047 levels) | 2,500 | 1,986 | 1,631,240 | 25.5 ms | 30,848 | 188,886 | 188,904 | 189,040 | 1,303 |
| `distinct-5-byte-names-7998` (1,125 names) | 7,998 | 19,420 | 7,328,736 | 115 ms | 11,424 | 229,535 | 241,016 | 255,904 | 4,770 |
| `colliding-5-byte-names-7998` (1,125 names) | 7,998 | 19,420 | 71,024,914 | 1.11 s | 11,424 | 229,535 | 241,016 | 255,904 | 4,770 |
| `distinct-5-byte-names-16384` (2,323 names) | 16,384 | 39,786 | 15,525,432 | 243 ms | 11,424 | 460,629 | 483,768 | 513,504 | 9,763 |
| `colliding-5-byte-names-16384` (2,323 names) | 16,384 | 39,786 | 284,345,925 | 4.44 s | 11,424 | 460,629 | 483,768 | 513,504 | 9,763 |
| `distinct-4-byte-names-16383` (2,710 names) | 16,383 | 40,945 | 18,841,202 | 294 ms | 11,424 | 481,116 | 504,540 | 541,336 | 11,376 |
| `colliding-4-byte-names-16383` (2,710 names) | 16,383 | 40,945 | 335,925,345 | 5.25 s | 11,424 | 481,116 | 504,540 | 541,336 | 11,376 |
| `over-size-16385` | 16,385 | refused for size | 66 | 0.001 ms | under 256 | 0 | 0 | 0 | 0 |

Bytes unless stated; time is cycles at 64 MHz. Board run 1 (a 560 KiB heap,
otherwise the same code, names `*-asset-names-*` for the 5-byte pairs)
gave the same stack, heap and allocation figures for every input it shared
with run 4, and cycle counts within 0.1 %. The first eight rows repeat the
footprint report's figures: heap identical, stack within 8 bytes, cycles at
64 MHz within 1.3 % (5.86 ms there for
`0a0f9d4c3b15`, 105 ms for the size limit).

### Flash and RAM

Sections of the image (`llvm-size`), bytes:

| Section | Size | Where |
|---|---:|---|
| vector table | 1,984 | flash |
| code | 317,584 | flash |
| read-only data | 148,468 | flash, of which 121,560 the compiled-in transactions |
| zero-initialised data | 610,424 | RAM: heap 589,824, receive buffer 16,384, report buffer and state 4,216 |
| stack | 44,936 | RAM, the rest up to `0x200A0000` |

Flash in all: 468,036 bytes (457 KiB) of 2,048 KiB, 22 %; without the
compiled-in transactions 346,476 bytes. The code is close to the
footprint measurement's with the decoder (318,452 bytes
there, with its measuring passes).

### Heap

The heap is what the RAM leaves once the 16,384-byte receive buffer, the
report buffer and a 40 KiB stack are placed (40 KiB is 1.25 times the
deepest stack measured, 31,912 bytes, for a datum nested 1,041 levels),
rounded down to 16 KiB: 576 KiB, 589,824 bytes.

That holds every transaction above with margin, the tightest being 2,710
four-byte asset names in one output (541,336 bytes, 8 % below). It does not
hold every transaction of at most 16,384 bytes. Heap use grows with the
number of assets, and one output can carry policies of 256 one-byte names,
5,200 assets in 16,382 bytes. Board run 2 (`inputs-heap-ladder.txt`,
policies of 256 one-byte names, one output; same firmware and heap as
run 4):

| Transaction | Assets | Review | Time | Stack | Heap peak | Heap high-water | Pi |
|---|---:|---:|---:|---:|---:|---:|---|
| `most-assets-5999` | 1,882 | 20,567 | 220 ms | 11,424 | 287,732 | 324,016 | refused |
| `most-assets-6998` | 2,204 | 24,057 | 272 ms | 11,424 | 325,996 | 365,896 | refused |
| `most-assets-8000` | 2,527 | 27,407 | 317 ms | 11,424 | 373,878 | 418,744 | refused |
| `most-assets-8998` | 2,838 | 30,710 | 371 ms | 11,424 | 427,892 | 482,800 | refused |
| `most-assets-9998` | 3,160 | 34,276 | 430 ms | 11,424 | 465,012 | 519,024 | refused |
| `most-assets-11000` | 3,483 | 37,783 | 485 ms | 11,424 | 518,454 | 577,808 | refused |
| `most-assets-11999` | 3,805 | stops: allocation of 10,944 bytes fails | | | | | refused |

At 11,999 bytes the decoder asks for 10,944 more bytes and the allocation
fails; the firmware prints the panic and stops (that run's image also held
three larger rungs, never reached, since removed). A hostile USB host can
therefore stop the controller with a transaction the size limit admits,
as it can with deep nesting. The heap cannot grow enough: the high-water
rises by about 160 bytes per asset, so 5,200 assets would need about
850 KB, more than the board's RAM.
Bounding it needs a limit both signers apply before decoding (on assets,
or on the size of the review), or a decoder that does not build the whole
review in memory: tracked as
[issue 64](https://github.com/paolino/air-gap-signer/issues/64), not part
of this work. The Pi refuses all of these transactions anyway (it runs out
of fuel).

Nesting: the operator set the depth limit to 256 levels (issue 59, not yet
merged). The 40 KiB stack covers the 1,041-level inputs measured here;
the stack and heap at 256 levels will be measured once that limit is in
`main`. Until then nested data is bounded only by the size limit.

### The fixed hasher

Without `std` the patched `serde_json` hashes map keys with FNV-1a, with
no secret seed, so the keys of a review can be chosen to collide. The
review keys an attacker chooses freely are asset names: under each
policy the decoder builds one map from each name (in hex) to its quantity.

`asset_names_tx colliding` searches names whose keys land, in this
firmware's map (indexmap 2.14.2 over hashbrown 0.17.2 on a 32-bit
target: the hash's low 32 bits, home slot from its low bits, 7-bit tag
from bits 25 to 31), on the same home slot with the same tag, so each new
key is compared with every earlier one; the tool checks every name with
the same hasher code as the patch. `distinct` makes names of the same
length counting up. One policy holds the most names when they are 4 bytes
long (each costs 6 bytes: 2,710 in 16,383 bytes); 5-byte names are
measured too:

| Names in one policy | Bytes | Ordinary | Colliding | Ratio |
|---|---:|---:|---:|---:|
| 1,125 of 5 bytes | 7,998 | 7,328,736 cycles, 115 ms | 71,024,914 cycles, 1.11 s | 9.7 |
| 2,323 of 5 bytes | 16,384 | 15,525,432 cycles, 243 ms | 284,345,925 cycles, 4.44 s | 18.3 |
| 2,710 of 4 bytes | 16,383 | 18,841,202 cycles, 294 ms | 335,925,345 cycles, 5.25 s | 17.8 |

The two transactions of a pair carry different asset names, so their
reviews differ in content; they have the same length and the same heap
use, and at 7,998 bytes each review is identical to the Pi's.

The cost of collisions grows with the square of the number of names
(doubling 1,125 to 2,323 multiplies the extra time by 4.2). The slowest of
the cases measured, 2,710 colliding names (the most names one policy can
carry within the size limit), takes 5.25 s; the board finishes it, with
the heap above. Spreading names over
several policies or outputs makes separate maps and costs less.

## Not verified

- **Nesting at the decided limit.** Stack and heap at 256 levels wait for
  issue 59 in `main`; the figures here are for 1,041 and 1,047 levels.
- **Worst cases other than nesting and assets.** Transactions full of
  certificates, governance proposals, or many outputs were not tried; the
  heap ladder shows that shape matters more than size.
- **Allocator.** The heap figures are for a first-fit allocator with
  nothing else allocating. The rest of the firmware (USB, display, secure
  element channel, signing) is not here and will need RAM this firmware
  now gives to the heap.
- **250 MHz.** Times are at 64 MHz with the instruction cache on.
- **Reproducibility across directories.** Rebuilt in the same checkout
  (port regenerated, `just build-stm32-decoder`) the image is identical,
  `e30abceb…`. A build in another directory was not tried; the footprint
  report found that cargo folds the absolute path of each path dependency
  into symbol names there, so the layout differs.
- **The Pi's thresholds.** The Pi's fuel runs out somewhere between 1,125
  and 1,411 names in one policy, and below 1,882 one-byte names over
  several policies; not located precisely.
- **Review fields not compared.** Certificates, withdrawals, datum
  hashes, reference scripts and validity starts appear in none of the
  inputs, so the board and the Pi were not compared on them.
- **The patched `consumes()`** in pallas-traverse is not exercised.
- **Not on the board in CI.** CI builds the firmware; flashing and the
  comparison with the Pi run only by hand, where the board is.

## Inputs

| File | Bytes | SHA-256 |
|---|---:|---|
| `interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor` | 1,492 | `ab433d517de8951b158d940d3c3a37acedefd944777f2e61b2273d39a0d1d179` |
| `interpreters/cardano-tx/tests/fixtures/46581875a39e.cbor` | 272 | `3949213138946d00c0ea9f6a3b57b7ab31881dac18f74e524f80e62bca1c1c83` |
| `interpreters/cardano-tx/tests/fixtures/9d9da28fdba6.cbor` | 193 | `63afccb64cf71432ceea47fd7995486eb70843ffffff871e477289bde6b8b328` |
| `interpreters/cardano-tx/tests/fixtures/f7f38dff538e.cbor` | 287 | `0c2380f30bafc56f07f4f3e72dae82a7d8bfc32ec96947a59539e9d94c72ebd1` |
| `hardware/stm32-measurements/decoder-footprint/inputs/size-limit-16384.cbor` | 16,384 | `062fee3c00d755ae48487036d1052ad3d39e92abb3c1c3af1b00d2380cc8f165` |
| `hardware/stm32-measurements/decoder-footprint/inputs/not-a-transaction.cbor` | 17 | `e2e27fd985c49f132e70acb2b3cf780cc2cbd0ccc5124145ab0a6a70d04fff29` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-2500.cbor` | 2,500 | `2817acb2fb50b4f1efb5dc1f1b62c4f1772a7b27f5ba97b0536a102c5c3bd1cc` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-metadata-2500.cbor` | 2,500 | `cc054d85bace7298f9343fcbccb324617f48af5e0868637d973b4974c0e36942` |
| `firmware/stm32-decoder/inputs/distinct-5-byte-names-7998.cbor` | 7,998 | `c81b3a3bf5e1bb7992519ef9c395a1d3750ee22aa15e6498bb726d0a5b7da33e` |
| `firmware/stm32-decoder/inputs/colliding-5-byte-names-7998.cbor` | 7,998 | `88967e399e53ab50f810d0d9b5700a1b7c2ed6484367cfc924deb0c91c780177` |
| `firmware/stm32-decoder/inputs/distinct-5-byte-names-16384.cbor` | 16,384 | `18fe3abe67e7e28d4f11bb4e560778afae1317233b31a5d5ac81feb6b221065f` |
| `firmware/stm32-decoder/inputs/colliding-5-byte-names-16384.cbor` | 16,384 | `d501e6bee679212251999dfaa4f9fb99a5aca713cd87fb0175af4a4fca73def2` |
| `firmware/stm32-decoder/inputs/distinct-4-byte-names-16383.cbor` | 16,383 | `602a42dc81c517e873bf3869287d37ba1f48cb442b1314d8b3bde27218613a06` |
| `firmware/stm32-decoder/inputs/colliding-4-byte-names-16383.cbor` | 16,383 | `47eb965a96b0a8cc345cd55abff15ee29ea2ec6f04760258659af4f59170852e` |
| `firmware/stm32-decoder/inputs/over-size-16385.cbor` | 16,385 | `251e0113ef59a985b7d092e598b4598bd2d0c20b504f8eac46cf2b881ef684a3` |
| `firmware/stm32-decoder/inputs/most-assets-5999.cbor` | 5,999 | `af057c7ec43e0b244fa4408d0a9278e314c3c1e9bf6c155768553defa8a4fb21` |
| `firmware/stm32-decoder/inputs/most-assets-6998.cbor` | 6,998 | `968e25d532bc41bb26b01874b08e668688f22ac378ac4e7fa84b6a9e582a2062` |
| `firmware/stm32-decoder/inputs/most-assets-8000.cbor` | 8,000 | `6c7a7ea858cfcd7e84ea464cad02b4987ac3f5f3ca0b24ae4566d2907fdf7393` |
| `firmware/stm32-decoder/inputs/most-assets-8998.cbor` | 8,998 | `6bdfa5eec43e585a82fd63d0139928c3b02205110ef68421abb75a493655d51b` |
| `firmware/stm32-decoder/inputs/most-assets-9998.cbor` | 9,998 | `a14dfa0248ab0b0d72976fb19b85954e3a46196838cb987a736c62c4b950f65e` |
| `firmware/stm32-decoder/inputs/most-assets-11000.cbor` | 11,000 | `d78408c2762f49ca044094dcc19fa7fc3afe65eed3156a41ee90d4fd3ce25fb6` |
| `firmware/stm32-decoder/inputs/most-assets-11999.cbor` | 11,999 | `f2bb0b74a1dfdfbe6a9b728109a6b2ee01b31e43a2364e44b70131982dabb434` |

The four fixtures are public mainnet transactions (named by the start of
their transaction IDs); every other input is synthetic, derived from
`0a0f9d4c3b15` or built by `asset_names_tx`. No keys are involved.
