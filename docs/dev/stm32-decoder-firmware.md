# Decoder firmware on the STM32H573

The Cardano transaction decoder that the Raspberry Pi signer runs as a WASM
module, built from the same source into firmware for the STM32H573
controller, running on the STM32H573I-DK board
([issue 60](https://github.com/paolino/air-gap-signer/issues/60)). It
follows the measurement in
[Decoder footprint on the STM32H573](stm32-decoder-footprint.md).

## Result

- **Same review as the Pi.** For every decoder test fixture, the
  size-limit transaction, the transactions at the nesting limit and one
  over it, and one transaction of 1,125 asset names, the board prints the
  Pi path's review or refusal byte for byte, refusal reason included:
  25 inputs, 73,464 bytes of output identical on board run 5.
- **Nesting limit, as on the Pi.** A transaction nested deeper than 256
  levels is refused before decoding with `the transaction nests deeper
  than 256 levels`, for an inline datum, a witness datum, a redeemer, a
  metadatum and a reference script, and for embedded CBOR under tags 25
  and 0; at 256 levels each is reviewed. At the limit the board needs at
  most 15,496 bytes of stack, 64,720 bytes of heap and 16.1 ms; a refusal
  takes 8,448 bytes of stack, one 82-byte allocation (the reason) and at
  most 1.5 ms. See [Nesting](#nesting).
- **Size limit.** A transaction longer than 16,384 bytes is refused before
  decoding, with nothing allocated, and the firmware goes on.
- **Resources** (64 MHz, instruction cache on): flash 496,448 bytes (24 %,
  of which 147,135 are the compiled-in test transactions), heap 576 KiB,
  stack 44,936 bytes; the size-limit transaction of the footprint report
  takes 110 ms, the largest heap of the test set is 541,336 bytes.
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
  5.25 s against 0.29 s for 2,710 ordinary names on board run 4, before
  the nesting check ([The fixed hasher](#the-fixed-hasher)), and 5.32 s
  against 0.31 s on board run 5 ([Measurements](#measurements)).
- **The two signers disagree on transactions with many assets.** The Pi's
  sandbox (16,000,000 fuel) runs out and refuses one output with 1,768
  5-byte asset names counting up (12,499 bytes) or more, and 2,682
  one-byte names over several policies (8,498 bytes); the board shows
  them. Above 16,384 bytes the board refuses and the Pi
  shows. The nesting check (issue 59) had made the Pi run out of fuel on
  one of the two 1,125-name transactions it reviewed before;
  [issue 67](https://github.com/paolino/air-gap-signer/issues/67) raised
  the sandbox's budget, and the Pi reviews it again, identically to the
  board. See [Identity with the Pi](#identity-with-the-pi).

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
  the Pi path's review tool prints it: the review JSON, or `REFUSED` with
  the decoder's reason. A panic or a fault prints its cause and ends the
  run.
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
| `same-as-pi` | the board's `JSON` or `REFUSED` line equals the Pi path's (`cardano_tx.wasm` in the signer's sandbox, through `pi-review-json`), byte for byte, refusal reason included |
| `at-limit` | as `same-as-pi`, and the Pi shows a review: a transaction nested 256 levels |
| `over-limit` | as `same-as-pi`, and the Pi refuses with `the transaction nests deeper than 256 levels` |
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
regenerate the committed files byte for byte. The nesting inputs not
taken from the footprint measurement come from
`firmware/stm32-decoder/tools/nesting_limit_tx.rs` (plain `rustc -O
--edition 2021`; `nesting_limit_tx witness-datum 256 <fixture> out.cbor`,
`redeemer`, `reference-script`, `inline-datum`, with `tag=25` or `tag=0`
for another tag than 24), which builds them from `0a0f9d4c3b15` as the
decoder's own tests do (`interpreters/cardano-tx/tests/nesting.rs`).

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
nested datums and metadata (metadata is decoded, not shown), reference
scripts (shown as `present`), witness datums and redeemers (decoded, not
shown), and one output with 1,125 asset names. No input carries
certificates, withdrawals, a datum hash or a validity start, so those
review fields are not compared.

## Identity with the Pi

`compare-with-pi.sh` on the report of board run 5 (the same steps as
`just stm32-decoder-on-board`, run one by one: `just build-stm32-decoder`,
`just build-wasm`, the footprint measurement's `run-on-board.sh`, then
the comparison):

```
PI-OUT-OF-FUEL distinct-5-byte-names-7998: the Pi runs out of fuel, the board shows a 19420-byte review
PI-OUT-OF-FUEL distinct-5-byte-names-16384: the Pi runs out of fuel, the board shows a 39786-byte review
PI-OUT-OF-FUEL colliding-5-byte-names-16384: the Pi runs out of fuel, the board shows a 39786-byte review
PI-OUT-OF-FUEL distinct-4-byte-names-16383: the Pi runs out of fuel, the board shows a 40945-byte review
PI-OUT-OF-FUEL colliding-4-byte-names-16383: the Pi runs out of fuel, the board shows a 40945-byte review
TOO-LARGE over-size-16385: refused by the board before decoding (0 allocations); the Pi JSON
IDENTICAL: 25 inputs, 73464 bytes of review output
```

Levels are the whole transaction's, as the nesting check counts them
(see [Nesting](#nesting)).

| Input | Bytes | Levels | Pi | Board |
|---|---:|---:|---|---|
| `0a0f9d4c3b15` | 1,492 | | shown | shown, identical |
| `46581875a39e` | 272 | | shown | shown, identical |
| `9d9da28fdba6` | 193 | | shown | shown, identical |
| `f7f38dff538e` | 287 | | shown | shown, identical |
| `size-limit-16384` | 16,384 | | shown | shown, identical |
| `not-a-transaction` | 17 | | refused: `not a Cardano transaction: ...` | refused, identical line |
| `deep-datum-2500` (datum of 1,041 levels) | 2,500 | 1,047 | refused: nesting | refused, identical line |
| `deep-metadata-2500` (metadatum of 1,047 levels) | 2,500 | 1,049 | refused: nesting | refused, identical line |
| `deep-datum-levels-250` (inline datum) | 1,708 | 256 | shown | shown, identical |
| `inline-datum-256-tag-25` | 1,581 | 256 | shown | shown, identical |
| `inline-datum-256-tag-0` | 1,580 | 256 | shown | shown, identical |
| `witness-datum-256` | 1,285 | 256 | shown | shown, identical |
| `redeemer-256` | 1,289 | 256 | shown | shown, identical |
| `deep-metadata-levels-254` (metadatum) | 1,707 | 256 | shown | shown, identical |
| `reference-script-256` | 1,706 | 256 | shown | shown, identical |
| `reference-script-256-tag-25` | 1,706 | 256 | shown | shown, identical |
| `deep-datum-levels-251` (inline datum) | 1,709 | 257 | refused: nesting | refused, identical line |
| `deep-datum-levels-251-tag-25` | 1,709 | 257 | refused: nesting | refused, identical line |
| `deep-datum-levels-251-tag-0` | 1,708 | 257 | refused: nesting | refused, identical line |
| `witness-datum-257` | 1,286 | 257 | refused: nesting | refused, identical line |
| `redeemer-257` | 1,290 | 257 | refused: nesting | refused, identical line |
| `deep-metadata-levels-255` (metadatum) | 1,708 | 257 | refused: nesting | refused, identical line |
| `reference-script-257` | 1,738 | 257 | refused: nesting | refused, identical line |
| `deep-reference-levels-251-tag-25` (reference script) | 1,865 | 257 | refused: nesting | refused, identical line |
| `distinct-5-byte-names-7998` | 7,998 | | shown (refused out of fuel from issue 59 to [issue 67](https://github.com/paolino/air-gap-signer/issues/67)) | shown, identical |
| `colliding-5-byte-names-7998` | 7,998 | | shown | shown, identical |
| `distinct-5-byte-names-16384` | 16,384 | | refused: out of fuel | shown |
| `colliding-5-byte-names-16384` | 16,384 | | refused: out of fuel | shown |
| `distinct-4-byte-names-16383` | 16,383 | | refused: out of fuel | shown |
| `colliding-4-byte-names-16383` | 16,383 | | refused: out of fuel | shown |
| `over-size-16385` | 16,385 | | shown | refused for size, nothing allocated |

"Refused: nesting" is the line `REFUSED name=<n> the transaction nests
deeper than 256 levels` on both sides. The firmware prints each refusal
with the decoder's reason, as the Pi path's review tool does since the
nesting check (issue 59); before, both printed a bare `REFUSED`.

**Changes from board run 4.** Four inputs give another line than in run
4. The cause is the nesting check in `main`; the firmware's only part is
printing the reason:

- `deep-datum-2500` and `deep-metadata-2500`, reviewed by both before,
  are now refused by both for nesting: 1,047 and 1,049 levels, over the
  limit;
- `not-a-transaction` is refused by both as before; the line now carries
  the reason;
- `distinct-5-byte-names-7998`, reviewed identically by both before, was
  refused by the Pi in this run: the nesting check took its sandbox over
  the budget of the time, and its expectation was `pi-out-of-fuel`. The
  board still shows it, with the same review length (19,420 bytes), heap
  and allocations as in run 4. Fixed by
  [issue 67](https://github.com/paolino/air-gap-signer/issues/67): the
  sandbox's budget is now 16,000,000 and the expectation `same-as-pi`
  again. The same run 5 report compared with the repaired module gives
  `IDENTICAL: 26 inputs, 92922 bytes of review output`, the four other
  `pi-out-of-fuel` inputs still refused for fuel; no new board run, the
  firmware being unchanged.

The fuel each module uses on the two 1,125-name transactions, against the
sandbox's budget of 10,000,000 (the sandbox's call, `alloc` then
`interpret`, repeated with the same engine settings and a larger budget,
outside the repository):

| Module | `distinct-5-byte-names-7998` | `colliding-5-byte-names-7998` | `0a0f9d4c3b15` |
|---|---:|---:|---:|
| before the nesting check (0d44d71, `987c7ad3…`) | 9,764,628 | 8,380,803 | 392,906 |
| `main` and this branch (`cdf98250…`) | 10,080,251 | 8,695,180 | 425,418 |

The check costs about 315,000 units of fuel on a 7,998-byte transaction,
enough to take the first over the budget. The figures agree with the
sandbox: it refuses `distinct-5-byte-names-7998` with `wasm trap: all
fuel consumed by WebAssembly` with `main`'s module and shows it with the
earlier one (`pi-review-json`, rerun for this report). Since issue 67 the
budget is 16,000,000 and the sandbox shows it with `main`'s module too.

The comparison can fail. Each change below was made to a copy of the
board's run 5 report, or to `inputs.txt` (restored afterwards and compared
with `cmp`), and the script run again:

| Change | Result |
|---|---|
| the reason of `redeemer-257`'s refusal: `256` to `255` | `DIFFERENT redeemer-257`, exit 1, the diff shows the lines |
| `witness-datum-256` reported refused for nesting instead of reviewed | `DIFFERENT witness-datum-256`, exit 1 |
| `reference-script-257` refused without a reason | `DIFFERENT reference-script-257`, exit 1 |
| `inputs.txt`: `deep-datum-levels-250` expected `over-limit` (board and Pi both review it) | `UNEXPECTED deep-datum-levels-250 (over-limit): the Pi printed 'JSON ...'`, exit 1 |
| `inputs.txt`: `deep-datum-levels-251` expected `at-limit` (board and Pi both refuse it) | `UNEXPECTED deep-datum-levels-251 (at-limit): the Pi printed 'REFUSED ...'`, exit 1 |
| nothing changed | `IDENTICAL: 25 inputs, 73464 bytes`, exit 0 |

The checks of board run 4 below exercise the script's other branches,
unchanged since:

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

The Pi path's fuel refusals, from the reference tool's error output:
`wasm trap: all fuel consumed by WebAssembly` for every `pi-out-of-fuel`
input (the script checks it for each).

**The Pi's module is the one in `main`.** `cardano_tx.wasm` built from
this branch and from `main` (35a2c49, in a clean copy) both have SHA-256
`cdf98250629eb53060827b2f78ab070484c1037ecf543ec08359a96fe1e1e710`: no
file of the decoder or of the Pi build changed. Control: the same build
of `main` with one character of `interpreters/cardano-tx` changed (`ADA`
to `ADa`) gives `215b971f…`. Before the nesting check the module was
`987c7ad3…` (0d44d71, rebuilt for this report).

## Measurements

Board run 5, image `b41bbb12…cfcfde6` built by `just build-stm32-decoder`
from commit `45cfa80` (the image built from the final commit is byte for
byte the same: inputs.txt expectations, comments and this page changed).
Read from the chip: `DBGMCU_IDCODE` `0x10076484`,
2,048 KiB of flash. The firmware switches the internal oscillator to
64 MHz and turns the instruction cache on (voltage scale and 3 flash wait
states unchanged), then spins 256 million cycles between two report
lines: the host's timestamps put them 4.00 s apart, 63.9 MHz (run 4:
3.97 s). The host's timestamps around the longest decode, 5.43 s, agree
with its cycle count, 5.32 s, so the 32-bit counter did not wrap.

Per transaction: cycles from the processor's cycle counter around the
call; stack as the deepest word overwritten below a painted stack (a known
4,096-byte frame measures 4,128 bytes; the method cannot see less than its
256-byte margin, so 256 means "under 256"); heap as the bytes held at
once, the same with the allocator's headers, and the highest heap address
reached, holes included, which is what the first-fit heap needs (a known
10,000-byte block measures 10,000 on all three). After each transaction
the heap is back to 0 bytes held (all 31). The receive buffer is outside
the heap. The rows at and over the nesting limit are in
[Nesting](#nesting).

| Transaction | Input | Review | Cycles | Time | Stack | Heap peak | Allocator peak | Heap high-water | Allocations |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `0a0f9d4c3b15` | 1,492 | 1,986 | 408,720 | 6.39 ms | 13,992 | 13,090 | 13,196 | 13,408 | 252 |
| `46581875a39e` | 272 | 423 | 116,248 | 1.82 ms | 13,192 | 3,495 | 3,540 | 3,576 | 75 |
| `9d9da28fdba6` | 193 | 226 | 72,882 | 1.14 ms | 13,352 | 2,979 | 3,008 | 3,096 | 51 |
| `f7f38dff538e` | 287 | 422 | 182,823 | 2.86 ms | 13,192 | 3,513 | 3,556 | 3,605 | 84 |
| `size-limit-16384` | 16,384 | 33,604 | 7,026,620 | 110 ms | 13,992 | 219,825 | 221,472 | 320,024 | 3,753 |
| `not-a-transaction` | 17 | refused | 9,275 | 0.14 ms | 8,528 | 196 | 200 | 200 | 7 |
| `deep-datum-2500` (1,047 levels) | 2,500 | refused | 69,540 | 1.09 ms | 8,448 | 82 | 84 | 82 | 1 |
| `deep-metadata-2500` (1,049 levels) | 2,500 | refused | 97,706 | 1.53 ms | 8,448 | 82 | 84 | 82 | 1 |
| `distinct-5-byte-names-7998` (1,125 names) | 7,998 | 19,420 | 7,669,183 | 120 ms | 13,992 | 229,535 | 241,016 | 255,904 | 4,770 |
| `colliding-5-byte-names-7998` (1,125 names) | 7,998 | 19,420 | 71,969,839 | 1.12 s | 13,992 | 229,535 | 241,016 | 255,904 | 4,770 |
| `distinct-5-byte-names-16384` (2,323 names) | 16,384 | 39,786 | 16,227,127 | 254 ms | 13,992 | 460,629 | 483,768 | 513,504 | 9,763 |
| `colliding-5-byte-names-16384` (2,323 names) | 16,384 | 39,786 | 287,705,798 | 4.50 s | 13,992 | 460,629 | 483,768 | 513,504 | 9,763 |
| `distinct-4-byte-names-16383` (2,710 names) | 16,383 | 40,945 | 19,721,801 | 308 ms | 13,992 | 481,116 | 504,540 | 541,336 | 11,376 |
| `colliding-4-byte-names-16383` (2,710 names) | 16,383 | 40,945 | 340,408,598 | 5.32 s | 13,992 | 481,116 | 504,540 | 541,336 | 11,376 |
| `over-size-16385` | 16,385 | refused for size | 47 | 0.001 ms | under 256 | 0 | 0 | 0 | 0 |

Bytes unless stated; time is cycles at 64 MHz.

**Against board run 4, before the nesting check.** Review output, heap
peak, allocator peak, heap high-water and allocations are identical for
every input that is still decoded. Three things changed, all from the
decoder in `main`:

- **Stack: 2,568 bytes more for every decoded transaction** (11,424 to
  13,992 for the largest; `not-a-transaction` 5,960 to 8,528). In this
  image the check is inlined into `cardano_tx::describe`: the walk has no
  symbol of its own (`llvm-nm` shows only its helpers,
  `nesting::Walk::byte`, `push`, `argument`, `completed`), and
  `describe` reserves 8,036 bytes of stack on entry, so the check's
  3,072 bytes of frames (256 of 12 bytes) stay reserved while the decoder
  runs under it. The footprint measurement's harness, which calls the
  same function, kept the ordinary stack unchanged at 11,432 bytes; the
  layout of this image differs. Keeping the check out of line is a change
  to the decoder, not made here.
- **Time: 1 % to 12 % more** for decoded transactions, the check's walk
  over the input (`0a0f9d4c3b15` 372,124 to 408,720 cycles; `9d9da28fdba6`
  64,951 to 72,882; the size-limit
  transaction 6,626,095 to 7,026,620; the slowest, 335,925,345 to
  340,408,598, 1.3 %).
- **The two nested inputs of about 1,040 levels are refused** before
  decoding: 82 bytes of heap (the reason) instead of 297,960 and 189,040,
  1.1 ms and 1.5 ms instead of 42.8 ms and 25.5 ms.

The heap ladder of board run 2 below was measured before the nesting
check and not repeated: its heap figures do not depend on the check (run
5 shows heap identical to the byte for every input decoded in both); its
stack is now 2,568 bytes higher and its times a few percent longer.

### Flash and RAM

Sections of the image (`llvm-size`), bytes:

| Section | Size | Where |
|---|---:|---|
| vector table | 1,984 | flash |
| code | 319,596 | flash |
| read-only data | 174,868 | flash, of which 147,135 the compiled-in transactions |
| zero-initialised data | 610,424 | RAM: heap 589,824, receive buffer 16,384, report buffer and state 4,216 |
| stack | 44,936 | RAM, the rest up to `0x200A0000` |

Flash in all: 496,448 bytes (485 KiB) of 2,048 KiB, 24 %; without the
compiled-in transactions 349,313 bytes. The code is close to the
footprint measurement's with the decoder (318,452 bytes
there, with its measuring passes).

### Heap

The heap is what the RAM leaves once the 16,384-byte receive buffer, the
report buffer and a 40 KiB stack are placed, rounded down to 16 KiB:
576 KiB, 589,824 bytes. The stack gets the rest, 44,936 bytes. The
deepest stack measured is now 15,496 bytes, for an inline datum at the
nesting limit: 40 KiB is 2.6 times that, and the 44,936 bytes 2.9 times.
The 40 KiB were set at 1.25 times 31,912 bytes, for a datum nested 1,041
levels; such a transaction is now refused before decoding, with
8,448 bytes of stack. The sizes are unchanged: the numbers do not require
a change, and the RAM the rest of the firmware (USB, display, signing)
will take is not known yet.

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
therefore stop the controller with a transaction the size limit admits.
(Deep nesting no longer can: it is refused before decoding, see
[Nesting](#nesting).) The heap cannot grow enough: the high-water
rises by about 160 bytes per asset, so 5,200 assets would need about
850 KB, more than the board's RAM.
Bounding it needs a limit both signers apply before decoding (on assets,
or on the size of the review), or a decoder that does not build the whole
review in memory: tracked as
[issue 64](https://github.com/paolino/air-gap-signer/issues/64), not part
of this work. The Pi refuses all of these transactions anyway (it runs out
of fuel).

### Nesting

The decoder refuses, before decoding, a transaction whose CBOR nests
deeper than 256 levels ([issue 59](https://github.com/paolino/air-gap-signer/issues/59)):
`cardano_tx::describe` runs the check first, so the firmware needed no
change to apply it, only to print the reason. Levels are counted over the
whole transaction, embedded CBOR under any tag included; how they are
counted, and why 256, is in the footprint report's
[Nesting](stm32-decoder-footprint.md#nesting). Each place a nested item
can sit gets 256 less the levels around it; the inputs put a list (a
native script for the reference script) at each, making the transaction
256 levels deep, then 257. Board run 5:

| Where | Input | Levels | Board | Stack | Heap peak | Heap high-water | Allocations | Cycles | Time |
|---|---|---:|---|---:|---:|---:|---:|---:|---:|
| inline datum | `deep-datum-levels-250` | 256 | shown | 15,496 | 63,894 | 64,064 | 754 | 1,029,090 | 16.1 ms |
| inline datum, tag 25 | `inline-datum-256-tag-25` | 256 | shown | 15,496 | 64,595 | 64,720 | 741 | 970,759 | 15.2 ms |
| inline datum, tag 0 | `inline-datum-256-tag-0` | 256 | shown | 15,496 | 64,595 | 64,720 | 741 | 970,915 | 15.2 ms |
| witness datum, set | `witness-datum-256` | 256 | shown | 14,312 | 62,230 | 62,448 | 501 | 829,976 | 13.0 ms |
| redeemer, map | `redeemer-256` | 256 | shown | 14,336 | 62,230 | 62,448 | 501 | 830,571 | 13.0 ms |
| metadatum, Shelley map | `deep-metadata-levels-254` | 256 | shown | 14,384 | 41,078 | 41,168 | 507 | 774,312 | 12.1 ms |
| reference script | `reference-script-256` | 256 | shown | 13,992 | 31,875 | 32,000 | 485 | 829,411 | 13.0 ms |
| reference script, tag 25 | `reference-script-256-tag-25` | 256 | shown | 13,992 | 31,875 | 32,000 | 485 | 831,572 | 13.0 ms |
| inline datum | `deep-datum-levels-251` | 257 | refused | 8,448 | 82 | 82 | 1 | 65,402 | 1.02 ms |
| inline datum, tag 25 | `deep-datum-levels-251-tag-25` | 257 | refused | 8,448 | 82 | 82 | 1 | 67,250 | 1.05 ms |
| inline datum, tag 0 | `deep-datum-levels-251-tag-0` | 257 | refused | 8,448 | 82 | 82 | 1 | 67,193 | 1.05 ms |
| witness datum, set | `witness-datum-257` | 257 | refused | 8,448 | 82 | 82 | 1 | 87,068 | 1.36 ms |
| redeemer, map | `redeemer-257` | 257 | refused | 8,448 | 82 | 82 | 1 | 86,027 | 1.34 ms |
| metadatum, Shelley map | `deep-metadata-levels-255` | 257 | refused | 8,448 | 82 | 82 | 1 | 95,591 | 1.49 ms |
| reference script | `reference-script-257` | 257 | refused | 8,448 | 82 | 82 | 1 | 90,403 | 1.41 ms |
| reference script, tag 25 | `deep-reference-levels-251-tag-25` | 257 | refused | 8,448 | 82 | 82 | 1 | 84,362 | 1.32 ms |

Bytes unless stated; time is cycles at 64 MHz. Every refusal is the line
`REFUSED name=<n> the transaction nests deeper than 256 levels`, and
every line, shown or refused, is identical to the Pi path's (see
[Identity with the Pi](#identity-with-the-pi)). The 82 bytes of heap are
one allocation, the reason's text; a refusal's 8,448 bytes of stack are
`describe`'s frame with the check in it: the decoder never runs.

At the limit the deepest stack is 15,496 bytes and the largest heap
high-water 64,720 bytes, 11 % of the heap; with the stack and heap sizes
above, the stack is 2.9 times and the heap 9 times what the limit needs.
Against the footprint measurement (datum at 256 levels): stack 2,560
bytes higher (12,936 there), close to the 2,568 bytes this image adds to
every decoded transaction for the inlined check; heap high-water
identical (64,064 bytes); time within 1 % (16.1 ms there).

The inputs: the inline datum and metadatum at 256 and 257, the retagged
datums at 257 and the retagged reference script at 257 are the footprint
measurement's (`hardware/stm32-measurements/decoder-footprint/inputs/`;
their names give the nested item's own depth); the witness datum,
redeemer and reference script cases, and the retagged ones at 256, are
built by `tools/nesting_limit_tx.rs` (their names give the whole
transaction's depth).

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
measured too (board run 4, before the nesting check; run 5 adds 1 % to 5 %,
see [Measurements](#measurements)):

| Names in one policy | Bytes | Ordinary | Colliding | Ratio |
|---|---:|---:|---:|---:|
| 1,125 of 5 bytes | 7,998 | 7,328,736 cycles, 115 ms | 71,024,914 cycles, 1.11 s | 9.7 |
| 2,323 of 5 bytes | 16,384 | 15,525,432 cycles, 243 ms | 284,345,925 cycles, 4.44 s | 18.3 |
| 2,710 of 4 bytes | 16,383 | 18,841,202 cycles, 294 ms | 335,925,345 cycles, 5.25 s | 17.8 |

The two transactions of a pair carry different asset names, so their
reviews differ in content; they have the same length and the same heap
use. At 7,998 bytes both reviews are identical to the Pi's (the ordinary
one except between the nesting check and
[issue 67](https://github.com/paolino/air-gap-signer/issues/67), when the
Pi ran out of fuel on it).

The cost of collisions grows with the square of the number of names
(doubling 1,125 to 2,323 multiplies the extra time by 4.2). The slowest of
the cases measured, 2,710 colliding names (the most names one policy can
carry within the size limit), takes 5.25 s; the board finishes it, with
the heap above. Spreading names over
several policies or outputs makes separate maps and costs less.

## Not verified

- **Worst case under the nesting limit.** At 256 levels the board was
  measured with lists of one element and a chain of `all` scripts, at
  each place an item can nest. A transaction 256 levels deep and wide at
  every level, up to 16,384 bytes, was not tried; the footprint report
  leaves the same case open.
- **Other forms around a nested item.** The witness datum was measured in
  its set form (tag 258), the redeemer in its Conway map form and the
  metadatum in the Shelley map form; the plain-list witness datum, the
  list redeemer and the tagged (Alonzo on) metadatum, covered by the
  decoder's tests on the host, were not run on the board.
- **Why the check's frames stay on the stack.** That the 2,568 extra
  bytes are the check's frames inlined into `describe` is read from the
  image (no symbol for the walk, `describe`'s 8,036-byte frame), not
  shown by building the image with the check out of line.
- **Worst cases other than nesting and assets.** Transactions full of
  certificates, governance proposals, or many outputs were not tried; the
  heap ladder shows that shape matters more than size.
- **Allocator.** The heap figures are for a first-fit allocator with
  nothing else allocating. The rest of the firmware (USB, display, secure
  element channel, signing) is not here and will need RAM this firmware
  now gives to the heap.
- **250 MHz.** Times are at 64 MHz with the instruction cache on.
- **The heap ladder after the nesting check.** Board run 2 was not
  repeated; see [Measurements](#measurements).
- **Reproducibility across directories.** Rebuilt in the same checkout
  from the final commit (`just build-stm32-decoder`) the image is
  identical to board run 5's, `b41bbb12…`. A build in another directory
  was not tried; the footprint report found that cargo
  folds the absolute path of each path dependency into symbol names
  there, so the layout differs.
- **The Pi's thresholds.** At 16,000,000 fuel the Pi's sandbox runs out
  between 1,696 and 1,768 5-byte names counting up in one policy
  (between 1,982 and 2,053 colliding ones), and between 2,599 and 2,682
  one-byte names over several policies: sweeps of 500 and 250 bytes
  built with `asset_names_tx`, measured with `wasm-fuel`; not located
  more precisely.
- **Review fields not compared.** Certificates, withdrawals, datum
  hashes and validity starts appear in none of the inputs, so the board
  and the Pi were not compared on them.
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
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-250.cbor` | 1,708 | `802bec4f83fdf663fabd78d1d3a14aaf15f47d751c6c5a256e92ab150247568a` |
| `firmware/stm32-decoder/inputs/inline-datum-256-tag-25.cbor` | 1,581 | `d0e73cde899af7d8c29814f5dccc3fd3a85f351c6b29a1a35c9f8bc421009063` |
| `firmware/stm32-decoder/inputs/inline-datum-256-tag-0.cbor` | 1,580 | `458fc02f32dda5422f75b0535e5b5d5dca95082b4380f05b04feb26dd7d1dffc` |
| `firmware/stm32-decoder/inputs/witness-datum-256.cbor` | 1,285 | `97f460c117d7322ab641d1a3c4cc7c6d5fc227e191dff25df1a8b8d151d16d6c` |
| `firmware/stm32-decoder/inputs/redeemer-256.cbor` | 1,289 | `cf8c6c266a40037572d3b23389ba9ad7ff33c321807750708eadaee37dbb2337` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-metadata-levels-254.cbor` | 1,707 | `6460d9ebee7fa7dfd340d45ca199e2c47b92710262db5302dba8ecb23f74169f` |
| `firmware/stm32-decoder/inputs/reference-script-256.cbor` | 1,706 | `cb69eaa3873f02ed7aa2a6d17876ebdc220c3e123f3ee96720596955b9ede12f` |
| `firmware/stm32-decoder/inputs/reference-script-256-tag-25.cbor` | 1,706 | `03de9e80760be316d8167b995310c783d63dce5246b99bd669b1e558c48d6425` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-251.cbor` | 1,709 | `237910c2bec5a57c591d44aebe5b763bcf13eeaac4e53eab789e9ebcece0ddca` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-251-tag-25.cbor` | 1,709 | `c9fd160c32362f7c29b595e2ce4993380f1e5a19f139084b4df21af603735d4d` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-251-tag-0.cbor` | 1,708 | `0c9e8239b1d89651d9683b8b7a0663af993017cbb41005f6f87ad0ada0e44d35` |
| `firmware/stm32-decoder/inputs/witness-datum-257.cbor` | 1,286 | `af6460cec737cae253ecedc6769894ffe4d84c9b3ce28496c155cd063575bf0e` |
| `firmware/stm32-decoder/inputs/redeemer-257.cbor` | 1,290 | `dd1e49ba680d43fade1ba66b16487a45a73fc9656a314bf7b99ff71614c5b89b` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-metadata-levels-255.cbor` | 1,708 | `4bd31b4c643b65ac1c2db9a7e7508c230e7b8cceebda4ad796a53d55ce29828e` |
| `firmware/stm32-decoder/inputs/reference-script-257.cbor` | 1,738 | `dc5498617a9084f075311af1d4a05245f259840819c923fc5ee837368ad742ef` |
| `hardware/stm32-measurements/decoder-footprint/inputs/deep-reference-levels-251-tag-25.cbor` | 1,865 | `ccc3e322af637d4feeee6fc3f21d59b2ae9c73f0f895504de0973a54acc001ab` |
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
`0a0f9d4c3b15` or built by `asset_names_tx` or `nesting_limit_tx`. No keys
are involved.
