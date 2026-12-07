# Decoder firmware on the STM32H573

The Cardano transaction decoder that the Raspberry Pi signer runs as a WASM
module, built from the same source into firmware for the STM32H573
controller, running on the STM32H573I-DK board
([issue 60](https://github.com/paolino/air-gap-signer/issues/60)). Since
[issue 64](https://github.com/paolino/air-gap-signer/issues/64) the
decoder is the streaming one of
[Streaming transaction decoder](streaming-decoder.md): it allocates
nothing, and its memory does not grow with what a transaction counts. The
first measurement is [Decoder footprint on the STM32H573](stm32-decoder-footprint.md).

## Result

- **Same review as the Pi, nothing allocated.** For every input of
  `inputs.txt` (68: the decoder fixtures, the size-limit transaction, the
  transactions at the nesting limit and one over it, the asset-name inputs,
  the heap ladder up to 16,382 bytes, transactions at the ledger's compact
  limit, the costliest valid transaction found, and the inputs built for
  the review of this work to exhaust the Pi's fuel), the
  board prints the Pi path's review or refusal byte for byte, refusal
  reason included, and reports 0 allocations: 907,239 bytes of output
  identical on board run 5.
- **Bounded memory.** Heap 0 for every input; stack at most 5,824 bytes;
  the decoder's fixed workspace 18,436 bytes, a static. Before, the heap
  grew about 160 bytes per asset: 577,808 bytes for 3,483 assets, and
  3,805 assets stopped the firmware.
- **No transaction of at most 16,384 bytes stops the board.** The heap
  ladder's inputs (1,882 to 5,200 one-byte names in one output) carry more
  names than the ledger accepts in one output, and both signers refuse
  them. Valid transactions full of names are reviewed: 4,029 names in
  outputs at the compact limit in 582 ms, 4,106 escaped names in no order
  in 587 ms, the costliest review found (70,580 bytes) in 478 ms; the
  slowest input tried, 4,186 names in an order built against the
  heapsort, takes 605 ms.
- **Colliding names cost what other names cost.** No map is built: 1,125
  colliding names take 10,464,821 cycles, 1,125 distinct ones 10,994,901
  (before: 71,969,839 against 7,669,183).
- **Faster and smaller.** The 16,384-byte transaction of the footprint
  report takes 39.1 ms (110 ms before); the code is 68,280 bytes of flash
  (319,596 before), with no port of pallas or `serde_json`; BLAKE2b, for
  the digests that find duplicate structured items, is about 22 KB of it.

## What the firmware is

`firmware/stm32-decoder/` is a bare-metal program (cortex-m-rt, no
operating system) that links `interpreters/cardano-tx` without its `std`
feature. Per transaction it calls `cardano_tx::check_size`, copies the
transaction into the receive buffer, `cardano_tx::check`s it there with a
static `Workspace`, and writes the review with `cardano_tx::write`: first
into a byte counter, inside the measurement, then over the debug channel
as it is written, with no buffer. There is no WASM interpreter on the
board.

- **Input.** Transactions are compiled into the image for now, from the
  list in `inputs.txt`; the USB input path is later work. Each one is
  copied into a single 16,384-byte receive buffer in RAM, where a USB
  transfer would put it.
- **Size limit.** 16,384 bytes, Cardano mainnet's `maxTxSize`. A longer
  transaction is refused before it is received, with the decoder's reason,
  the line the Pi prints: `the transaction is longer than 16384 bytes`.
- **Memory.** The decoder needs no heap. The firmware keeps a 16 KiB
  first-fit heap (`embedded-alloc` `LlffHeap`) and its counting allocator
  only to show that: a known 10,000-byte block measures 10,000, every
  transaction 0. The stack takes the rest of the 640 KiB (455,728 bytes,
  beside the review model's text buffer and entry state and the display's
  band of pixel rows), with the stack limit register set so an overflow
  faults.
- **Report.** Over the debug probe's RTT channel: chip identity and clock,
  then per transaction its cost and its review line, printed exactly as
  the Pi path's review tool prints it.
- **Clock.** 250 MHz since issue 72 (`src/clock.rs`: PLL1 from the
  internal oscillator, voltage scale 0, five flash wait states), checked
  by the host from two report lines 10⁹ cycles apart; the decoder's
  figures below were measured at 64 MHz and are labelled so.
- **Display.** Since issue 72 the firmware drives the kit's display
  (`src/lcd.rs`) and draws the review on it, checked by reading the
  controller's memory back: [The review on the STM32 kit's display](kit-display.md).
- **Four images.** A library (`src/lib.rs`: clock, display driver, a page
  drawn band by band, the stack painting, and since issue 73 the kit's
  controls, `src/controls.rs`, and the panel the shared loops draw on,
  `src/panel.rs`) and four binaries: the report (`stm32-decoder`, this
  page); the kit's demo (`kit-demo`, `just stm32-kit-demo <name> [pin]`),
  one transaction's review paged with the controls, the PIN practice first
  with `pin`; the switch traces replayed against the host (`kit-replay`,
  `just stm32-replay-on-board`); and the wiring check and bounce
  measurement (`kit-controls-check`, `just stm32-controls-check`): see
  [The controls and the PIN on the STM32 kit](kit-controls.md).
- **Interrupts.** The report image and `kit-controls-check` (which reads
  the controls in a tight loop) enable none; `kit-demo` and `kit-replay`
  run the SysTick interrupt every millisecond to sample the controls.
- **Its own workspace.** The crate has its own `Cargo.lock` and build
  directory, outside the repository's workspace.

## Build, flash, compare

In the repository's nix shell (it has the Cortex-M33 target):

```sh
# formatting, clippy, the image
just build-stm32-decoder

# flash and run on the board (BOARD_HOST, default sesimbra), then compare
# the report with the Pi path, input by input
just stm32-decoder-on-board report.log
```

`build-stm32-decoder` is part of `just ci`. `stm32-decoder-on-board` uses
the footprint measurement's `scripts/run-on-board.sh`: probe-rs 0.32.0 run
as the user, holding `/tmp/air-gap-signer-board.lock` on the board's host,
writing only the flash pages of the image.

The comparison, `firmware/stm32-decoder/scripts/compare-with-pi.sh`, reads
the same `inputs.txt` the firmware is built from and checks each
transaction by the expectation listed there; every input must also report
0 allocations:

| Expectation | Check |
|---|---|
| `same-as-pi` | the board's `JSON` or `REFUSED` line equals the Pi path's (`cardano_tx.wasm` in the signer's sandbox, through `pi-review-json`), byte for byte, refusal reason included |
| `reviewed`, `at-limit` | as `same-as-pi`, and the Pi shows a review |
| `over-limit` | as `same-as-pi`, and the Pi refuses with `the transaction nests deeper than 256 levels` |
| `too-large` | as `same-as-pi`, and the Pi refuses with `the transaction is longer than 16384 bytes` |

It fails if the report does not reach `DONE`, if the numbers of results,
measurements and inputs differ, or if a result is not for the input in its
position. Shown to fail on copies of board run 1's report:

| Change | Result |
|---|---|
| nothing changed | `IDENTICAL: 43 inputs, 207708 bytes of review output, 0 allocations each`, exit 0 |
| one byte of a review: fee `0.327115` to `0.327116` | `DIFFERENT 0a0f9d4c3b15`, exit 1 |
| one input reported with `allocations=1` | `ALLOCATED 46581875a39e: allocations=1`, exit 1 |
| one board result removed | `inputs listed: 43, board results: 42, ...`, exit 1 |

The asset-name inputs come from `firmware/stm32-decoder/tools/asset_names_tx.rs`
(plain `rustc -O --edition 2021`; `colliding 5 16384`, `distinct 4 16384`,
`most-assets 16384`, `compact-limit 16384`, ...), which regenerates the
committed files byte for byte; `largest-review-16383` from the decoder's
tests (`cases::largest_review_tx`, a test checks the committed copy); the
nesting inputs from `firmware/stm32-decoder/tools/nesting_limit_tx.rs` and
the footprint measurement's inputs.

## The review model on the board

Since [issue 71](https://github.com/paolino/air-gap-signer/issues/71) the
firmware also runs the review the signer shows (`crates/review-model`):
each review the decoder accepts is written once more, into a 98,304-byte
text buffer, and walked as the host walks it, with 18,432
bytes of entry state; every screen goes into a digest, and the full
walk's pages are printed when small. Board runs 5 and 6 walked at
22 × 11, then taken for the Pi's grid; the Pi draws 21 × 11
([The grids](shared-review-model.md#how-screens-unchanged-is-proved)). The stack left to the firmware is
467,744 bytes (from 589,744), the buffers taking the difference.

```sh
# flash, run the walks (BOARD_TIMEOUT, default 2400 seconds), compare
firmware/stm32-decoder/scripts/run-walks-on-board.sh <image> report.log
firmware/stm32-decoder/scripts/compare-walks.sh report.log [inputs list]
# the second image: the rest of the corpora
STM32_DECODER_INPUTS=inputs-review-corpora.txt cargo build --locked --release
```

The report format, the two images and the results (same screens as the
host on 640,709 presses, 0 allocations, stack at most 6,760 bytes,
slowest press 170.9 ms at 64 MHz on the largest reviews) are in
[Shared review model](shared-review-model.md#on-the-board). The
decoder's own report and `compare-with-pi.sh` are unchanged.

## Measurements

Board run 5, image `b4e7af2a…` built by `just build-stm32-decoder` from
commit `8a91739`. Read from the chip: `DBGMCU_IDCODE` `0x10076484`, 2,048
KiB of flash. The firmware runs at 64 MHz with the instruction cache on; 256
million cycles between two report lines took 3.946 s by the host's
timestamps (64.9 MHz).

Per transaction: cycles from the processor's cycle counter around checking
it and writing its review into the counter; stack as the deepest word
overwritten below a painted stack (a known 4,096-byte frame measures
4,128; under 256 bytes the method cannot see, shown as 256). Heap is 0 for
every input, held, peak and high-water alike, and is not repeated below.

| Transaction | Bytes | Board | Review bytes | Cycles | Time | Stack |
|---|---:|---|---:|---:|---:|---:|
| `0a0f9d4c3b15` | 1,492 | shown | 1,986 | 200,945 | 3.14 ms | 5,552 |
| `46581875a39e` | 272 | shown | 423 | 56,573 | 0.88 ms | 5,356 |
| `9d9da28fdba6` | 193 | shown | 226 | 38,622 | 0.60 ms | 5,548 |
| `f7f38dff538e` | 287 | shown | 422 | 143,453 | 2.24 ms | 5,356 |
| `size-limit-16384` | 16,384 | shown | 33,604 | 2,502,987 | 39.11 ms | 5,808 |
| `not-a-transaction` | 17 | refused: an item has the wrong type | 0 | 2,950 | 0.05 ms | 3,888 |
| `deep-datum-2500` | 2,500 | refused: the transaction nests deeper than 256 levels | 0 | 68,265 | 1.07 ms | 3,888 |
| `deep-metadata-2500` | 2,500 | refused: the transaction nests deeper than 256 levels | 0 | 92,928 | 1.45 ms | 3,856 |
| `deep-datum-levels-250` | 1,708 | shown | 2,405 | 297,674 | 4.65 ms | 5,552 |
| `inline-datum-256-tag-25` | 1,581 | refused: a datum or script is not wrapped in tag 24 | 0 | 123,387 | 1.93 ms | 5,552 |
| `inline-datum-256-tag-0` | 1,580 | refused: a datum or script is not wrapped in tag 24 | 0 | 125,118 | 1.95 ms | 5,552 |
| `witness-datum-256` | 1,285 | shown | 1,986 | 280,243 | 4.38 ms | 5,552 |
| `redeemer-256` | 1,289 | shown | 1,986 | 283,719 | 4.43 ms | 5,552 |
| `deep-metadata-levels-254` | 1,707 | shown | 1,986 | 292,700 | 4.57 ms | 5,552 |
| `reference-script-256` | 1,706 | shown | 1,673 | 311,550 | 4.87 ms | 5,552 |
| `reference-script-256-tag-25` | 1,706 | refused: a datum or script is not wrapped in tag 24 | 0 | 143,666 | 2.24 ms | 5,552 |
| `deep-datum-levels-251` | 1,709 | refused: the transaction nests deeper than 256 levels | 0 | 66,205 | 1.03 ms | 3,888 |
| `deep-datum-levels-251-tag-25` | 1,709 | refused: the transaction nests deeper than 256 levels | 0 | 66,096 | 1.03 ms | 3,888 |
| `deep-datum-levels-251-tag-0` | 1,708 | refused: the transaction nests deeper than 256 levels | 0 | 65,908 | 1.03 ms | 3,888 |
| `witness-datum-257` | 1,286 | refused: the transaction nests deeper than 256 levels | 0 | 85,415 | 1.33 ms | 3,888 |
| `redeemer-257` | 1,290 | refused: the transaction nests deeper than 256 levels | 0 | 86,085 | 1.35 ms | 3,888 |
| `deep-metadata-levels-255` | 1,708 | refused: the transaction nests deeper than 256 levels | 0 | 93,866 | 1.47 ms | 3,888 |
| `reference-script-257` | 1,738 | refused: the transaction nests deeper than 256 levels | 0 | 88,758 | 1.39 ms | 3,888 |
| `deep-reference-levels-251-tag-25` | 1,865 | refused: the transaction nests deeper than 256 levels | 0 | 84,840 | 1.33 ms | 3,888 |
| `distinct-5-byte-names-7998` | 7,998 | shown | 19,420 | 10,994,901 | 171.80 ms | 5,808 |
| `colliding-5-byte-names-7998` | 7,998 | shown | 19,420 | 10,464,821 | 163.51 ms | 5,808 |
| `distinct-5-byte-names-16384` | 16,384 | refused: a multi-asset value is too big to compact | 0 | 1,167,345 | 18.24 ms | 5,356 |
| `colliding-5-byte-names-16384` | 16,384 | refused: a multi-asset value is too big to compact | 0 | 1,166,329 | 18.22 ms | 5,356 |
| `distinct-4-byte-names-16383` | 16,383 | refused: a multi-asset value is too big to compact | 0 | 1,292,433 | 20.19 ms | 5,356 |
| `colliding-4-byte-names-16383` | 16,383 | refused: a multi-asset value is too big to compact | 0 | 1,270,833 | 19.86 ms | 5,356 |
| `over-size-16385` | 16,385 | refused: the transaction is longer than 16384 bytes | 0 | 66 | 0.00 ms | 256 |
| `most-assets-5999` | 5,999 | refused: a multi-asset value is too big to compact | 0 | 4,506,716 | 70.42 ms | 5,808 |
| `most-assets-6998` | 6,998 | refused: a multi-asset value is too big to compact | 0 | 4,613,886 | 72.09 ms | 5,808 |
| `most-assets-8000` | 8,000 | refused: a multi-asset value is too big to compact | 0 | 4,711,506 | 73.62 ms | 5,808 |
| `most-assets-8998` | 8,998 | refused: a multi-asset value is too big to compact | 0 | 4,814,524 | 75.23 ms | 5,808 |
| `most-assets-9998` | 9,998 | refused: a multi-asset value is too big to compact | 0 | 4,932,513 | 77.07 ms | 5,808 |
| `most-assets-11000` | 11,000 | refused: a multi-asset value is too big to compact | 0 | 5,040,037 | 78.75 ms | 5,808 |
| `most-assets-11999` | 11,999 | refused: a multi-asset value is too big to compact | 0 | 5,147,260 | 80.43 ms | 5,808 |
| `most-assets-16382` | 16,382 | refused: a multi-asset value is too big to compact | 0 | 5,612,834 | 87.70 ms | 5,808 |
| `compact-limit-5999` | 5,999 | shown | 16,454 | 13,748,099 | 214.81 ms | 5,808 |
| `compact-limit-8999` | 8,999 | shown | 24,672 | 20,038,491 | 313.10 ms | 5,808 |
| `compact-limit-11999` | 11,999 | shown | 32,922 | 27,582,664 | 430.98 ms | 5,808 |
| `compact-limit-16383` | 16,383 | shown | 44,946 | 37,230,396 | 581.72 ms | 5,808 |
| `largest-review-16383` | 16,383 | shown | 70,580 | 30,580,947 | 477.83 ms | 5,808 |
| `fuel-attack-bomb-k18-m826-rev` | 16,375 | shown | 130 | 16,483,637 | 257.56 ms | 5,356 |
| `fuel-attack-bomb-k19-m778-rev` | 16,370 | shown | 130 | 16,322,253 | 255.04 ms | 5,356 |
| `fuel-attack-bomb-k20-m735-rev` | 16,369 | shown | 130 | 16,262,339 | 254.10 ms | 5,356 |
| `fuel-attack-bomb-k20-m735-s13` | 16,369 | shown | 130 | 16,262,933 | 254.11 ms | 5,356 |
| `fuel-attack-p-k20-m735-s7` | 16,369 | shown | 130 | 16,262,711 | 254.10 ms | 5,356 |
| `fuel-attack-pl-k32-m151` | 16,378 | shown | 130 | 10,353,294 | 161.77 ms | 5,356 |
| `fuel-attack-f1-shuffled-2byte-escaped-4106-names` | 16,383 | shown | 72,083 | 37,571,012 | 587.05 ms | 5,808 |
| `fuel-attack-f1b-reversed-2byte-escaped-4106-names` | 16,369 | shown | 72,020 | 36,150,308 | 564.85 ms | 5,808 |
| `fuel-attack-f2-byron128-x120` | 16,368 | shown | 25,449 | 31,950,201 | 499.22 ms | 5,356 |
| `fuel-attack-f3-props-identical-prefix-k32-m428` | 16,383 | shown | 223 | 15,658,449 | 244.66 ms | 5,356 |
| `fuel-attack-f4-inline-datum-empty-lists-16250` | 16,347 | shown | 32,747 | 6,883,811 | 107.56 ms | 5,356 |
| `fuel-attack-f5-aux-empty-lists-16296` | 16,384 | shown | 223 | 6,352,031 | 99.25 ms | 5,356 |
| `fuel-attack-f6-stacked-253-tags-x63` | 16,089 | shown | 223 | 2,592,098 | 40.50 ms | 5,356 |
| `fuel-attack-f7-minimal-shelley-outputs-x441` | 16,366 | shown | 41,583 | 3,998,521 | 62.48 ms | 5,356 |
| `fuel-attack-f8-indef-allegra-aux` | 87 | shown | 223 | 35,382 | 0.55 ms | 5,356 |
| `fuel-attack-b3-all1-f65-vshape-n2505` | 16,383 | shown | 43,086 | 27,905,398 | 436.02 ms | 5,808 |
| `fuel-attack-canon2-all1-vshape-rev-n4186` | 16,383 | shown | 70,539 | 36,877,847 | 576.22 ms | 5,808 |
| `fuel-attack-a7-nonmin-ai26-2byte-n2027` | 16,380 | shown | 36,736 | 26,151,068 | 408.61 ms | 5,808 |
| `fuel-attack-a7b-nonmin-ai27-2byte-n1357` | 16,377 | shown | 24,846 | 21,489,579 | 335.77 ms | 5,356 |
| `fuel-attack-a11-cert-relays-k5407-tiny-review` | 16,383 | shown | 156 | 19,213,898 | 300.22 ms | 5,356 |
| `fuel-attack-a12-script-ref-native-k5427-tiny-review` | 16,384 | shown | 252 | 5,531,629 | 86.43 ms | 5,356 |
| `fuel-attack-b3-canon-all1-heapsort-killer-n4186` | 16,383 | shown | 70,539 | 38,709,634 | 604.84 ms | 5,808 |
| `fuel-attack-a5-1byte-printable-n4839` | 16,382 | shown | 73,013 | 30,013,702 | 468.96 ms | 5,808 |
| `fuel-attack-a6-all257-1byte-n5182` | 16,384 | shown | 63,019 | 36,848,776 | 575.76 ms | 5,808 |

Times are cycles at 64 MHz. Every line, shown or refused, is identical to
the Pi path's; the refusals carry the decoder's reason as the Pi prints it.

**Against the decoder before (board runs 4 and 5, commit `cf45d77`):**

| | Before | Now |
|---|---:|---:|
| heap, largest test transaction | 541,336 B (2,710 names) | 0 |
| heap, 3,483 assets | 577,808 B | refused: too big to compact, 0 B |
| deepest stack | 15,496 B (datum at 256 levels) | 5,808 B (asset-heavy reviews) |
| `size-limit-16384` | 110 ms | 39.1 ms |
| `0a0f9d4c3b15` | 6.39 ms | 3.14 ms |
| 1,125 colliding names | 1.12 s | 163.5 ms |
| code in flash | 319,596 B | 68,280 B |

### At 250 MHz (issue 72)

Board run 10 (issue 72), image of `inputs.txt` built from commit
`5000f6e`, the clock at 250 MHz (10⁹ cycles between two report lines took
3.94 s by the host's time stamps). Every review and refusal line is still
identical to the Pi path's (`compare-with-pi.sh`: 68 inputs, 907,239 bytes
of review output, 0 allocations each), and the walks of the review model
identical to the host's at the Pi's grid, 21 × 11.

The cycles of the 68 inputs against board run 5's at 64 MHz above: on
average 1.03 times as many (0.96 to 1.19: five flash wait states instead
of the reset setting, where the instruction cache misses), so times are
about 3.9 times shorter:

| Transaction | Cycles at 64 MHz | Time | Cycles at 250 MHz | Time |
|---|---:|---:|---:|---:|
| `0a0f9d4c3b15` | 200,945 | 3.14 ms | 213,224 | 0.85 ms |
| `size-limit-16384` | 2,502,987 | 39.11 ms | 2,518,454 | 10.07 ms |
| `largest-review-16383` | 30,580,947 | 477.83 ms | 30,534,235 | 122.14 ms |
| `compact-limit-16383` | 37,230,396 | 581.72 ms | 37,149,199 | 148.60 ms |
| `fuel-attack-b3-canon-all1-heapsort-killer-n4186`, the slowest | 38,709,634 | 604.84 ms | 38,628,090 | 154.51 ms |
| `not-a-transaction`, the largest ratio | 2,950 | 0.05 ms | 3,509 | 0.01 ms |

The deepest stack of the decoder is 6,096 bytes on this image (5,808 at
board run 5); the decoder's source is unchanged, and where the 288 bytes
come from (the compiler's inlining in a larger image is a guess) was not
investigated. The image measured: code 141,976 bytes, read-only data
690,696 (the compiled-in transactions and the glyphs), zero-initialised
data 192,904; at the final commit, which also counts the counter waits a
single reading would have started early, 142,092, 690,720 and 192,908.

### Flash and RAM

Sections of the image (`llvm-size`), bytes:

| Section | Size | Where |
|---|---:|---|
| vector table | 1,984 | flash |
| code | 68,280 | flash |
| read-only data | 672,196 | flash, of which 662,717 the compiled-in transactions |
| zero-initialised data | 64,640 | RAM: workspace 27,652, receive buffer 16,384, heap 16,384, report buffer and state |
| stack | 589,744 | RAM, the rest up to `0x200A0000` |

### Heap and the issue 64 limit

Before the streaming decoder the heap grew with the number of assets,
about 160 bytes each; one output with 3,805 one-byte names (11,999 bytes)
stopped the firmware, and 5,200 would have needed about 850 KB. Now the
decoder allocates nothing: its memory is the static workspace (the key
table, 16,384 bytes, the digest table, 9,216 bytes, and 256 frames of 8
bytes) and the stack. The heap
ladder now runs to `most-assets-16382`, the most one-byte names one output takes in 16,384
bytes; every rung is refused, and by both signers, because the ledger
refuses an output whose multi-asset value is too big to compact
(44 x names + 28 x policies > 65,535: 1,488 names under one policy at
most). Transactions the ledger accepts with outputs at that limit, 1,488
two-byte names each, are the `compact-limit-` ladder: up to 4,029 names in
16,383 bytes, reviewed in 582 ms with 5,808 bytes of stack and no
heap.

### Nesting

The nesting check (issue 59) is unchanged and still runs first: every
input over 256 levels is refused with `the transaction nests deeper than
256 levels`, in at most 1.5 ms and 3,888 bytes of stack. At the limit,
every input is reviewed with at most 5,552 bytes of stack and 4.9 ms
(before: 15,496 bytes and 16.1 ms), except the three that wrap a datum or a
reference script in a tag other than 24: the Conway ledger reads those only
under tag 24, and both signers now refuse them with `a datum or script is
not wrapped in tag 24`. One over the limit, they are refused for nesting
first, as before.

### No map, no hasher

The decoder before built the review as a `serde_json` map, whose patched
`no_std` copy hashed keys with FNV-1a, a fixed hasher: names chosen to
collide made each new key compare with every earlier one, up to 5.32 s for
2,710 names. The streaming decoder builds no map: it finds duplicate keys
and sorts the assets with a table of positions sorted in place, worst case
O(k log k) whatever the keys: a heapsort, whose comparisons do not depend
on the order (see the design page's Fuel; names written in order no
longer sort faster). Colliding and distinct names now take the same time
(163.5 and 171.8 ms for 1,125 names), and the inputs of 2,323 and
2,710 names are refused as too big to compact.

## Not verified

- **The rest of the firmware.** USB, secure element and signing are not
  in this image; their RAM is not counted. The display is (issue 72).
- **250 MHz.** The table of measurements above is at 64 MHz; at 250 MHz
  the first image was measured again (above); the second image's decoder
  figures were not set side by side (its review comparisons were: run 11,
  202 walks identical, 15,995 screens read back equal).
- **Shapes not tried.** The board ran the corpus above; the decoder's
  differential tests on the host cover every certificate kind, governance
  action and body field, but those hand-built transactions were not run on
  the board.
- **Reproducibility across directories.** As before, cargo folds the
  absolute path of each path dependency into symbol names, so an image
  built in another directory has another layout.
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
| `firmware/stm32-decoder/inputs/most-assets-16382.cbor` | 16,382 | `2c644e4c58475a9ae2367038747beb16f914217c2adb46c9a313ca6733292961` |
| `firmware/stm32-decoder/inputs/compact-limit-5999.cbor` | 5,999 | `fa6bcc802cf8d12f3420133f005245d0f23b1dd7b2cf80548782ff4ab210e994` |
| `firmware/stm32-decoder/inputs/compact-limit-8999.cbor` | 8,999 | `d71531bb6dd73228d4b9aed1306cfd1a635e418f5ac6383aa336b34d70173eac` |
| `firmware/stm32-decoder/inputs/compact-limit-11999.cbor` | 11,999 | `a4bb925cb79ef0568f8cb8dcf21160456b6237b5aa5f714f51ad2040e36e7491` |
| `firmware/stm32-decoder/inputs/compact-limit-16383.cbor` | 16,383 | `931394e5f0f300c34472cd5e48e7e84cf7f158abc759174bb6afa9ff707ea691` |
| `firmware/stm32-decoder/inputs/largest-review-16383.cbor` | 16,383 | `542052cf5814eeb62860fb178ce010ed2aaba1ac4412d4ba13f3f5f4cb741419` |
| `firmware/stm32-decoder/inputs/fuel-attack-bomb-k18-m826-rev.cbor` | 16,375 | `b90eb46736e909b675ed85631529c1aa34bf106fe9357832e9c70005a4d4d151` |
| `firmware/stm32-decoder/inputs/fuel-attack-bomb-k19-m778-rev.cbor` | 16,370 | `a2523eaff4a2b3c4432e642cd9341161fb3ed46808811bca5e2f77660199f4e1` |
| `firmware/stm32-decoder/inputs/fuel-attack-bomb-k20-m735-rev.cbor` | 16,369 | `b559b8b4ffea22bb633b170d7473f697ebc969f4eaa896ba5ff65c96e63d2a3e` |
| `firmware/stm32-decoder/inputs/fuel-attack-bomb-k20-m735-s13.cbor` | 16,369 | `44924c71436628c9d0c5783f0cec76d35992f781a57c0049a432c204cbcdf45b` |
| `firmware/stm32-decoder/inputs/fuel-attack-p-k20-m735-s7.cbor` | 16,369 | `ddd2d707402b75c076bf602bd72cdd8b140684b7678ca23c242aa7b2a788b664` |
| `firmware/stm32-decoder/inputs/fuel-attack-pl-k32-m151.cbor` | 16,378 | `80636d695b29b1029162f341503010cc385dd2887154aaeb0b2b7afeb30bb74e` |
| `firmware/stm32-decoder/inputs/fuel-attack-f1-shuffled-2byte-escaped-4106-names.cbor` | 16,383 | `0cd4da27ae7e80493f2459ee54c14645dee775df1ce5f7b77ae355c566de25ce` |
| `firmware/stm32-decoder/inputs/fuel-attack-f1b-reversed-2byte-escaped-4106-names.cbor` | 16,369 | `1f0892395684ddfee30f888c362b4c3cfc4010cc541628f5ee285c19f4ab012e` |
| `firmware/stm32-decoder/inputs/fuel-attack-f2-byron128-x120.cbor` | 16,368 | `a268bc13c13739336ea3b57644d8dd629b399739251e99b35e2206111b79f71e` |
| `firmware/stm32-decoder/inputs/fuel-attack-f3-props-identical-prefix-k32-m428.cbor` | 16,383 | `17c47db93a145f5d89d2758e9e1135956d9cf8e2f16c713a2205e8fbe82f5f52` |
| `firmware/stm32-decoder/inputs/fuel-attack-f4-inline-datum-empty-lists-16250.cbor` | 16,347 | `a8df3f3be487d43be2b977cd7d66c7107b17e87fb045d507ae202c8624ec573e` |
| `firmware/stm32-decoder/inputs/fuel-attack-f5-aux-empty-lists-16296.cbor` | 16,384 | `ea879c971ae76b3710bc388cfb07068f5a603be184ddf7bf1135131141349d22` |
| `firmware/stm32-decoder/inputs/fuel-attack-f6-stacked-253-tags-x63.cbor` | 16,089 | `38d1f0fb0eec2a9c61c2b5fff01fe498bfd80014afab20918590b1f46677c63c` |
| `firmware/stm32-decoder/inputs/fuel-attack-f7-minimal-shelley-outputs-x441.cbor` | 16,366 | `4ad2677749b3fc663b65146bb84ddc9945815d736d55d81014567b90b3aa93d0` |
| `firmware/stm32-decoder/inputs/fuel-attack-f8-indef-allegra-aux.cbor` | 87 | `704e12b6b59c4ee14580f433129ef527c4ec72d6ed8659859e34f1d5dd9bb86c` |
| `firmware/stm32-decoder/inputs/fuel-attack-b3-all1-f65-vshape-n2505.cbor` | 16,383 | `c4008b248d30831a0ff15b9affab673291081b3eaff19e307dabf9ce738fccfb` |
| `firmware/stm32-decoder/inputs/fuel-attack-canon2-all1-vshape-rev-n4186.cbor` | 16,383 | `ce5398f9cab76dd0bfe11685be917b02bf1f7b4b45977fa8cb0251e316539841` |
| `firmware/stm32-decoder/inputs/fuel-attack-a7-nonmin-ai26-2byte-n2027.cbor` | 16,380 | `6c1c4e26782eee61094f7f0930bff0d9fc51b3d05c534566764f10b2ba1d800a` |
| `firmware/stm32-decoder/inputs/fuel-attack-a7b-nonmin-ai27-2byte-n1357.cbor` | 16,377 | `fd4215e9762ea9945db5d417b4e1b11e98ae087b8325c513897dd05ae7677bb6` |
| `firmware/stm32-decoder/inputs/fuel-attack-a11-cert-relays-k5407-tiny-review.cbor` | 16,383 | `8d9c42ef362b1a69f42416e812b086841e15c584f0917fc87dc8e6940a7cc75f` |
| `firmware/stm32-decoder/inputs/fuel-attack-a12-script-ref-native-k5427-tiny-review.cbor` | 16,384 | `d9f22db51ac1291345ab780aaa99df65101751a0d55432c559439c5f47c84b33` |
| `firmware/stm32-decoder/inputs/fuel-attack-b3-canon-all1-heapsort-killer-n4186.cbor` | 16,383 | `497e11629edd5137b26e0710f4a4a69221b162b785de77d62cd27a8a8ecd5943` |
| `firmware/stm32-decoder/inputs/fuel-attack-a5-1byte-printable-n4839.cbor` | 16,382 | `9a0316436b0a607f415e9a4c814f97e9c7f9a643005ae91606709af3a6479b21` |
| `firmware/stm32-decoder/inputs/fuel-attack-a6-all257-1byte-n5182.cbor` | 16,384 | `0ead2cdea45628a7dca07a9d5d341b71fb67ddc19e0138cfaef07e91328c8e40` |

The four fixtures are public mainnet transactions (named by the start of
their transaction IDs); every other input is synthetic, built by the tools
named above, by the decoder's tests, or for the review of this work. No
keys are involved.
