# Decoder footprint on the STM32H573

Can the Cardano transaction decoder that shows the owner what they sign
run inside the STM32H573 controller's firmware, and at what cost? This
page answers with numbers measured on the STM32H573I-DK board
([issue 55](https://github.com/paolino/air-gap-signer/issues/55)).

!!! note "The decoder measured here has been replaced"
    Everything below measures the decoder built on pallas and `serde_json`,
    as it was up to commit `cf45d77`. Since issue 64 the decoder is the
    streaming one of [Streaming transaction decoder](streaming-decoder.md):
    no allocation, no port of pallas, a fixed workspace; its board figures
    are in the [firmware report](stm32-decoder-firmware.md#measurements),
    its fuel in [Fuel](streaming-decoder.md#fuel). The measurement's own
    firmware, the pallas port and its flash and comparison scripts were
    removed with it: check out `cf45d77` to run the steps of
    [Reproduce](#reproduce) again.

## Verdict

**Fits, with changes.** The limiting resource is RAM.

| | Measured | Board | Share |
|---|---:|---:|---:|
| Flash added by the decoder (`opt-level = "s"`), nesting check included | 335,104 B (327 KiB) | 2,048 KiB | 16 % |
| Heap needed, largest well-formed transaction (16,384 B) | 320,024 B (313 KiB) | 640 KiB RAM | 49 % |
| Stack, deepest, well-formed transactions | 11,432 B | | 2 % |
| Stack, deepest, transactions nested to the 256-level limit | 12,936 B | | 2 % |
| Decode time, 16,384-byte transaction, 64 MHz, instruction cache on | 110 ms | | |
| Decode time, 1,492-byte mainnet transaction, same clock | 6.4 ms | | |

The changes it needs:

1. **A `no_std` port of pallas 1.4 and `serde_json`.** The decoder itself
   only needed its `std` uses turned into `core` and `alloc` (behind a
   feature, the Raspberry Pi build unchanged); its libraries needed a
   mechanical rewrite plus six small patches, listed in
   [What had to change](#what-had-to-change). Upstream pallas does not
   build without `std` today.
2. **A bound on nesting, the same for both signers.** Transactions whose
   datum or metadata nested a few thousand levels deep, well inside the
   16,384-byte limit and still decoded and shown by the Pi, exhausted the
   board's 640 KiB and stopped the firmware with an allocation failure. The
   decoder now refuses, before decoding, any transaction nested deeper
   than 256 levels, with the same stated reason on the board and on the
   Pi; at the limit the board needs 12,936 B of stack and 64,064 B of
   heap. See [Nesting](#nesting).

The other route, a small WASM interpreter in the firmware, was not
measured: the brief asks for it only if the native route does not fit or
if it can be shown to matter, and the native route fits.

## The board

Read from the chip by the firmware on every run (registers of the STM32H5
reference manual, RM0481):

| What | Read | Meaning |
|---|---|---|
| `DBGMCU_IDCODE` | `0x10076484` | device 0x484, the STM32H562/563/573 family |
| flash size register (`0x08FFF80C`) | 2048 | 2 MiB of flash |
| `RCC_CR` at reset | `0x0014002B` | internal 64 MHz oscillator divided by 2: 32 MHz |
| `FLASH_ACR` | `0x00000013` | 3 flash wait states |
| `ICACHE_CR` at reset | `0x00000004` | instruction cache off |

RAM: 640 KiB at `0x2000_0000` (SRAM1 256 KiB, SRAM2 64 KiB, SRAM3
320 KiB), from the probe-rs 0.32 description of the STM32H573II. The
firmware uses all of it: heap from `0x2000_0000`, stack from the top at
`0x2009_FF28`.

## Method

`hardware/stm32-measurements/decoder-footprint/firmware` is a bare-metal
program (cortex-m-rt, no operating system) that links the decoder crate
`interpreters/cardano-tx` built without `std`, gives it a first-fit heap
(`embedded-alloc` `LlffHeap`, 576 KiB) and reports over the debug probe's
RTT channel. The inputs are compiled into flash. For each input it calls
`cardano_tx::describe` and turns the result into the JSON string, exactly
the work the Pi's WASM module does in `interpret`.

How each number is obtained:

- **Flash**: section sizes of the linked image (`llvm-size`). The decoder's
  share is the difference between the firmware and the same firmware with
  the decoder replaced by a stub (`--features without-decoder`); both
  carry the same inputs. Largest contributors by `cargo bloat`.
- **Stack**: before each call the unused stack is filled with a marker
  word; afterwards the lowest overwritten word gives the deepest point
  reached. The stack limit register (`MSPLIM`) is set to the bottom of the
  stack, so an overflow faults instead of running into the heap.
  Control: a function with a known 4,096-byte frame measures 4,128 bytes.
- **Heap**: the global allocator counts the bytes held, and the run
  reports three peaks: bytes requested and held at once (`heap peak`); the
  same as the allocator sees it, with block headers (`allocator peak`);
  and the highest heap address reached, holes between blocks included
  (`high-water`), which is the heap the decoder needs with this allocator.
  Control: a 10,000-byte allocation measures 10,000 on all three. After
  every input all memory is returned (0 bytes left).
- **Time**: the processor's cycle counter (`DWT_CYCCNT`) around the call.
  The clock is checked independently: the firmware spins 128 million
  cycles at the reset clock and 256 million after the switch, between two
  report lines, and the host's timestamps of those lines give 31.8–32.1
  MHz and 63.6–65.3 MHz over five runs (the timestamps resolve about
  0.1 s). Two passes: at the reset clock (32 MHz, cache off), then with
  the instruction cache on and the oscillator undivided (64 MHz), voltage
  scale and wait states unchanged.

The flash, RAM and time figures below come from the board run of
2026-12-04 with the nesting check, firmware image `5b344593…0000` built
from commit `273fe55`; the breakdown of code by crate and the input
comparison's failure checks come from issue 55's board run 10, image
`ca038ccd…5b47`. Rebuilt from the committed source in the same directory,
the image has identical vector table, code and read-only data. Built in
another directory from identical sources (checked with `diff`), the code
is laid out differently, because cargo folds the absolute path of each
path dependency into its symbol names; that image was not run on the
board. Layout moves cycle counts by a few percent (below), not stack,
heap or output.

## Flash

| Build | Code | Read-only data | Total flash | Decoder's share |
|---|---:|---:|---:|---:|
| `opt-level = "s"` | 320,124 | 166,356 | 488,464 | **335,104** |
| `opt-level = "z"` | 268,984 | 167,796 | 438,764 | 285,404 |
| `opt-level = 3` | 539,896 | 180,836 | 722,716 | 569,356 |
| stub instead of decoder, `"s"` | 9,404 | 141,972 | 153,360 | |

Bytes; the read-only data includes the 138,655 bytes of test inputs,
present in the stub build too. The nesting check added 1,604 bytes to the
decoder's share at `"s"` (333,500 before it). The breakdown that follows
was taken before the check. Of the 311 KiB of code at `"s"`, `cargo bloat` attributes
217 KiB to `pallas_traverse`: with link-time optimisation the decoders of
every era's transaction body, witness set, certificate, governance action
and protocol-parameter update are inlined there, because `describe` reads
any era. Then the core library 39 KiB (formatting, strings), minicbor
11 KiB, `cardano_tx` 10 KiB, the measurement harness 11 KiB, pallas-addresses
5 KiB, `serde_json` 3.4 KiB.

## RAM and time per transaction

| Transaction | Input | Output JSON | Stack | Heap peak | Allocator peak | High-water | Allocations | Cycles at 32 MHz | Time at 32 MHz | Cycles at 64 MHz, cache on | Time at 64 MHz |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `0a0f9d4c3b15` | 1,492 | 1,986 | 11,432 | 13,090 | 13,196 | 13,408 | 252 | 599,371 | 18.7 ms | 408,076 | 6.38 ms |
| `46581875a39e` | 272 | 423 | 10,632 | 3,495 | 3,540 | 3,576 | 75 | 164,912 | 5.15 ms | 116,420 | 1.82 ms |
| `9d9da28fdba6` | 193 | 226 | 10,792 | 2,979 | 3,008 | 3,096 | 51 | 99,487 | 3.11 ms | 72,322 | 1.13 ms |
| `f7f38dff538e` | 287 | 422 | 10,632 | 3,513 | 3,556 | 3,605 | 84 | 246,823 | 7.71 ms | 182,545 | 2.85 ms |
| size limit | 16,384 | 33,604 | 11,432 | 219,825 | 221,472 | 320,024 | 3,753 | 10,772,616 | 337 ms | 7,054,463 | 110 ms |
| not a transaction | 17 | refused | 8,816 | 196 | 200 | 200 | 7 | 12,003 | 0.38 ms | 9,010 | 0.14 ms |

Bytes unless stated. Time is cycles divided by the nominal 32 or 64 MHz.
Measured with the nesting check (board run of 2026-12-04, image from
commit `273fe55`). Before the check, stack and heap were the same to the
byte, except 5,968 bytes of stack for the input that is not a transaction
(the check's own 3,232 bytes now come first); the check adds 2 to 12 % to the time
(the build-to-build variation alone is up to 3 %), from
547,021 cycles at 32 MHz for `0a0f9d4c3b15` and 10,145,673 for the
size-limit transaction.

- The four mainnet transactions are the decoder's test fixtures. The
  size-limit transaction is built from `0a0f9d4c3b15` by repeating its
  outputs (102 outputs, 33.6 KB of review JSON) and closing with one
  output whose assets make the whole exactly 16,384 bytes
  (`size-limit-tx`). It is synthetic: its witnesses no longer match its
  body; the decoder does not check them.
- **16,384 bytes** is Cardano mainnet's `maxTxSize`: in the current
  protocol parameters (Koios `cli_protocol_params`, epoch 671, protocol
  version 11.0, fetched 2026-12-04) and in the mainnet Shelley genesis
  (`protocolParams.maxTxSize`).
- The largest transaction needs 313 KiB of heap address range although
  at most 216 KiB is live at once: the first-fit allocator leaves holes
  while the JSON grows. In the real firmware the 16 KiB request itself
  also sits in RAM (here it is in flash).
- Cycle counts move by up to 3 % between builds that place the code
  differently (instruction cache off, 3 wait states): `0a0f9d4c3b15`
  measured 541,323 to 557,407 cycles across runs 4 to 10. Images that
  differ only in data layout (runs 5, 6 and 8) repeat to within a cycle. Heap and stack figures are
  identical in every run.
- The board's top speed, 250 MHz, needs the highest voltage scale and
  5 wait states. That was not tried, so no time at 250 MHz is claimed.

## Output identical to the Raspberry Pi

`scripts/compare-with-pi.sh` takes the board's report and compares, byte
for byte, every `JSON` or `REFUSED` line, with the refusal's stated
reason, against what the Pi path prints: the `cardano_tx.wasm` that
`just build-wasm` builds, run in the signer's own sandbox
(`signer_core::wasm_sandbox`, through `reference/src/pi_review_json.rs`).
It covers the six ordinary inputs and the nineteen nested ones.

```
IDENTICAL: 25 inputs (16 refused), 46560 bytes of review output
```

(board run of 2026-12-04, with the nesting check). It can fail:

- one byte of the board's output changed (`0.327115` to `0.327116` in the
  size-limit fee): `DIFFERENT`, the diff shows that line;
- one byte of an input changed (fee `700000` to `700001` in
  `9d9da28fdba6.cbor`, restored afterwards, hash checked): `DIFFERENT`;
- one refusal's reason changed (`256` to `255` for
  `deep-native-levels-10001`): `DIFFERENT`.

The Pi's module states a refusal's reason since the nesting check (the
sandbox's `interpret_error`, below): before, the Pi path printed a bare
`REFUSED`. The review of the four mainnet fixtures is byte-identical
before and after the check, on the host (`describe`) and through the
sandbox: 3,642 and 3,153 bytes.

## Nesting

The USB host is untrusted, so a transaction can be built to be expensive.
Plutus data (inline datums) and metadata nest; `deep-nesting-tx` builds
transactions whose inline datum, or metadata, is a list nested as deeply
as the size allows. Native scripts nest too (`all [all [...]]`).

### Before the bound

| Input | Levels | Pi (WASM sandbox) | Board |
|---|---:|---|---|
| datum, 2,500 B | 1,041 | shown | shown, identical; stack 31,920 B, heap high-water 297,960 B, 43 ms at 64 MHz |
| metadata, 2,500 B | 1,047 | shown | shown, identical; stack 30,856 B, heap high-water 189,040 B, 26 ms |
| metadata, 6,000 B | 4,547 | shown | stops: allocation of 327,680 B fails |
| datum, 6,000 B | 4,541 | shown | stops: allocation of 524,288 B fails |
| datum, 16,384 B | 14,925 | refused: sandbox fuel exhausted | stops: allocation of 524,288 B fails |
| metadata, 16,384 B | 14,931 | refused: sandbox fuel exhausted | stops: allocation of 327,680 B fails |

Board results with a 576 KiB heap (the most this RAM allows next to the
stack); with 384 KiB the 16,384-byte datum already failed asking for
262,144 bytes. Pallas 1.4 decodes nested data without recursion, keeping
its own stack of frames in a vector on the heap, and that vector doubles
as the nesting deepens. Some recursion remains elsewhere: the stack grows
too, from 11,432 bytes to 31,920 at 1,041 levels. On the Pi, nesting of 4,541 levels is shown and
7,541 refused (the sandbox's 10 million fuel units, the budget then, run out); the exact
threshold was not located. A native script nested 10,001 levels (16,489 B,
built by hand from `0a0f9d4c3b15`; the generator's `deep-native-levels-10001`
is 16,061 B) was shown by the host decoder and by the Pi's WASM path alike.

So for depths between roughly 1,000 and 7,500 levels the two signers
differ: the Pi shows a review, the board stops.

### The bound: 256 levels

Both signers now refuse, before decoding, a transaction whose CBOR nests
deeper than **256 levels** ([issue 59](https://github.com/paolino/air-gap-signer/issues/59)),
with the same stated reason. The count is over the whole transaction:

- a leaf (integer, byte or text string, simple value, float) is level 0;
- an array, a map or a tag is one level above the deepest item it holds;
  map keys count like values; a Plutus constructor `121([...])` is two
  levels, the tag and its list;
- a byte string right after a tag may hold embedded CBOR (an inline
  datum, a reference script): when its content is well-formed CBOR, it is
  counted as the item inside the tag. Any tag, not only the standard 24:
  pallas reads the bytes of an inline datum or a reference script as CBOR
  whatever tag wraps them (`CborWrap` in `pallas-codec`). A big
  integer's bytes (tags 2 and 3) are counted only if they happen to be
  well-formed CBOR, so a real integer adds at most its own length;
- the transaction is refused if any item is deeper than 256.

Counting the whole transaction, rather than each datum and metadatum,
needs no knowledge of where each era puts them and covers native scripts
too. A nested item therefore gets 256 less the levels around it, which
depend on the CBOR form the transaction uses:

| Where | Form | Levels around it | Its own depth allowed |
|---|---|---:|---:|
| inline datum | output map, datum option, tag | 6 | 250 |
| datum in the witness set | set, tag 258 / plain list | 4 / 3 | 252 / 253 |
| redeemer | map (Conway) / list of entries | 4 / 4 | 252 |
| metadatum | tag 259 (Alonzo on) / `[metadata, scripts]` (Mary) / map (Shelley) | 4 / 3 / 2 | 252 / 253 / 254 |
| native script in the witness set | set, tag 258 / plain list | 4 / 3 | 252 / 253 |
| native script as a reference script | output map, tag, `[0, script]` | 6 | 250 |

`deep-nesting-tx`'s levels are the nested item's own depth; its metadata
uses the Shelley map, so its 1,047-level metadatum is a transaction 1,049
levels deep, and its 1,041-level datum one 1,047 levels deep. The tests
(`interpreters/cardano-tx/tests/nesting.rs`) build each case at a whole
transaction of 256 levels (reviewed) and 257 (refused).

### Why 256: mainnet

46,434 mainnet transactions, every transaction of 3,550 sampled
blocks (3,292 of them hold transactions), read as raw CBOR from the public Koios API (`/blocks`, `/block_txs`, `/tx_cbor`)
on 2026-12-04 and measured with the count above
([`survey/`](https://github.com/paolino/air-gap-signer/tree/main/hardware/stm32-measurements/decoder-footprint/survey)).
Blocks were drawn at random (seeds 59 and 60): 3,100 over the Alonzo era
to the tip (block 14,285,728) and 150 over the Shelley to Mary eras,
plus the 300 most recent blocks.

| Measure | Items | Median | 99th percentile | Deepest |
|---|---:|---:|---:|---:|
| whole transaction | 46,434 | 7 | 18 | **31** |
| inline datum | 11,933 | 5 | 12 | 22 |
| datum in the witness set | 17,151 | 10 | 14 | 19 |
| redeemer | 25,599 | 2 | 10 | 27 |
| metadatum | 52,624 | 0 | 5 | 11 |
| native script (witness set and auxiliary data; reference scripts only in the whole count) | 6,321 | 3 | 3 | 5 |

The deepest, 31 levels, are seven transactions whose redeemer nests 27
levels in a recursive structure (one constructor pattern repeated four
times, as in `fc24d0f20c46cefd0c505df63c85a34ee44f4e6e463c8956ea652f8027782f8a`):
such depth grows with the data. 256 is eight times the deepest seen and a
quarter of the 1,041 levels the board already reviewed before the bound.

### After the bound

`deep-nesting-tx ... levels=d` builds inputs at the limit and one over;
the firmware runs the check alone (`CHECK`) and then the whole decoder
(`MEASURE`) on each, at 64 MHz with the instruction cache on. Board run
of 2026-12-04, image from commit `273fe55`:

| Input | Whole transaction | Board | Stack | Heap high-water | Time |
|---|---:|---|---:|---:|---:|
| datum, 250 levels | 256 | shown | 12,936 | 64,064 | 16.1 ms |
| datum, 251 levels | 257 | refused | 9,048 | 82 | 0.94 ms |
| metadatum, 254 levels | 256 | shown | 11,824 | 41,168 | 12.0 ms |
| metadatum, 255 levels | 257 | refused | 9,048 | 82 | 1.37 ms |
| native script, 253 levels | 256 | shown | 11,432 | 28,944 | 11.2 ms |
| native script, 10,001 levels | 10,004 | refused | 9,048 | 82 | 1.55 ms |
| datum, 1,041 / 4,541 / 14,925 levels | | refused | 9,048 | 82 | 0.94 ms |
| metadatum, 1,047 / 4,547 / 14,931 levels | | refused | 9,048 | 82 | 1.37 ms |
| datum, 251 levels, tag 25 / tag 0 | 257 | refused | 9,048 | 82 | 0.94 ms |
| datum, 4,541 / 14,925 levels, tag 25 | | refused | 9,048 | 82 | 0.94 ms |
| reference script, 249 levels, tag 25 | 255 | shown | 11,432 | 31,288 | 13.5 ms |
| reference script, 251 levels, tag 25 | 257 | refused | 9,048 | 82 | 1.23 ms |
| reference script, 9,929 levels, tag 25 (16,382 B) | 9,935 | refused | 9,048 | 82 | 1.23 ms |

Bytes; time is the decoder's cycles at 64 MHz. Every refusal reads `the
transaction nests deeper than 256 levels`, and every line, shown or
refused, is identical to the Pi path's (see
[Output identical](#output-identical-to-the-raspberry-pi)). The 82 bytes
of heap are one allocation, the reason's text. Before the bound the board reviewed the
1,041-level datum with 31,920 bytes of stack and 297,960 of heap and
stopped from 4,541 levels; it now stops on none.

The check alone, at 256 levels: 3,232 bytes of stack, no heap, 91,495
cycles (1.4 ms). It walks the CBOR without recursion and without
allocating, keeping one 12-byte frame per open level, 256 at most; it
runs before the decoder and returns, so the deepest stack of an ordinary
transaction is unchanged (11,432 bytes). A first version kept 32-byte
frames and copied them once: 16,528 bytes, which raised every
transaction's stack to 22,120 bytes; the board run caught it.

On the Pi the same check runs in both paths: inside `cardano_tx.wasm` for
a request without a review protocol, where the sandbox now carries the
module's reason (`interpret_error`, bounded to 1 KiB) instead of a bare
failure, and natively in `conway_preview` for the Cardano review. Both
end in `Cannot review this stick: the transaction nests deeper than 256
levels` (the Pi's display code, read, not run on a Pi). The same holds when the embedded CBOR
of an inline datum or a reference script carries a tag other than 24,
which the decoder accepts: the check counts the bytes after any tag, so
those inputs are refused too (a first version counted only tag 24 and
let a retagged 4,541-level datum through to the decoder; the review
caught it). The 14,925-level inputs that ran the sandbox out of fuel are now
refused with that reason. The check runs before decoding: decoding first
on the host, in a test, overflowed a 2 MiB thread stack on the
14,925-level datum.

## Fuel

The nesting check costs the Pi fuel of its own: its sandbox counts every
WebAssembly instruction of `cardano_tx.wasm` against one budget per call
([issue 67](https://github.com/paolino/air-gap-signer/issues/67)). With
the old budget of 10,000,000 the check made the Pi refuse, out of fuel,
`distinct-5-byte-names-7998`, which it reviewed before the check.

**Cause: the decoder was already near the limit, and the check tips it
over.** `wasm-fuel` (below) counts the fuel of each call. On the 48
inputs of the corpus (the three input directories and the four
fixtures), the walk alone costs 20 to 46 fuel per byte of the large
inputs, 3 to 5 % of their decoding; `distinct-5-byte-names-7998` took
9,764,628 before the check (2.4 % to spare) and 10,080,251 with it,
314,304 of which is the walk. Of the 32 inputs the Pi reviewed before the
check, it is the only one refused after other than the 14 the check
refuses for depth. (Three of the 16,384-byte deep inputs did not finish
before the check even with a thousand times the fuel: the decoder
overflowed its stack after 13.9 to 23.5 million; the sandbox ran out of
fuel first.)

The walk's cost depends on the shape of the CBOR, though, and some shapes
are cheap to decode and dear to walk. Walk alone, per byte, on about
16 KB of one shape:

| Shape | Fuel per byte | 16,384 bytes |
|---|---:|---:|
| nested one-item lists `[[…[]…]]`, repeated | 288 | 4.72 M |
| empty lists or empty maps | 264 | 4.33 M |
| lists of one integer | 211 | |
| a byte of embedded CBOR after tag 2 | 134–180 | |
| one-byte integers | 82–125 | |
| empty byte strings | 74 | |

Metadata made of a list of empty lists is legitimate and costs the
decoder only about 710 fuel per byte, so there the walk adds 36 %: at
14,000 bytes the decoding took 9,938,370 and, with the walk, 13,475,368.
With the old budget every such transaction between about 10,500 and
14,100 bytes was reviewed before the check and refused after it.

**Repair: the budget is now 16,000,000** (`FUEL_LIMIT`, a fixed constant
in `crates/signer-core/src/wasm_sandbox.rs`). A Cardano transaction is
at most 16,384 bytes; before the check, everything the Pi reviewed took
at most 10,000,000; the walk adds at most 4.72 million over 16,384
bytes on the costliest shape found. So what the Pi reviewed before needs
at most about 14.72 million now, and 16 million leaves 1.28 million
(8 % of the budget) for costlier shapes, up to 366 fuel per byte. The
walk is unchanged, so the board is unchanged. The budget stays below
18,691,903, the cheapest of the four inputs the board comparison expects
the Pi to refuse for fuel (`firmware/stm32-decoder/inputs.txt`).

| | Fuel at 10 M (before the check) | at 10 M (with it) | at 16 M |
|---|---:|---:|---|
| `distinct-5-byte-names-7998` | 9,764,628 reviewed | 10,080,251 out of fuel | reviewed |
| metadata of empty lists, 14,000 B | 9,938,370 reviewed | 13,475,368 out of fuel | reviewed |
| `most-assets-5999` / `-6998` / `-8000` | 11.0 / 12.9 / 14.7 M out of fuel | 11.6 / 13.5 / 15.4 M out of fuel | reviewed |
| `colliding-5-byte-names-16384` and the three other `pi-out-of-fuel` inputs | 18.1–22.7 M | 18.7–23.4 M | out of fuel |

Worst case: the costliest input of the corpus the Pi now reviews is
`most-assets-8000`, 15,441,795 fuel; anything costlier stops at
16,000,000. A call that runs out at 16,000,000 took 2.0 to 2.8 ms on the
development host (wasmtime with cranelift); on a Pi it was not measured.
Every review the Pi gives now (21 inputs) is byte-identical to the one
the module before the check gives.

The worst case and the margin hold for transactions of at most 16,384
bytes. The Pi path does not enforce that size (it shows
`over-size-16385`), and a larger input can cost the walk more: a
57,806-byte one, built by the reviewer, runs out of 16,000,000. Such an
input is not a valid Cardano transaction.

Where the Pi now runs out (inputs from `asset_names_tx`, sweeps of 500
and 250 bytes): between 1,696 and 1,768 5-byte names counting up in one
policy (11,995 and 12,499 bytes), between 1,982 and 2,053 colliding ones,
and between 2,599 and 2,682 one-byte names over several policies (8,249
and 8,498 bytes).

`interpreters/cardano-tx/tests/fuel.rs` holds the repair: each of the 32
corpus inputs the Pi reviewed before the check is reviewed with the
host's JSON byte for byte, or refused for depth with the host's reason
(18 reviewed, 14 refused); and the 14,000-byte metadata of empty lists is
reviewed. Both tests fail on `35a2c49` with `all fuel consumed by
WebAssembly` and pass now.

## What had to change

### The decoder (`interpreters/cardano-tx`)

A default feature `std`. With it off and `alloc` on, the crate is
`#![no_std]` and imports `Box`, `String`, `format!`, `Cow` and `Range`
from `alloc` and `core`. The `std` feature turns on exactly the features
the workspace gives `serde_json` and `hex`, so the Pi's module is
byte-identical (an intermediate version that listed different features
for those two produced a functionally equal but differently laid out
module, `d4108818…`). No line of decoding logic changed.

### Its libraries

`port/prepare-crates.sh` extracts pallas-codec, pallas-crypto,
pallas-addresses, pallas-primitives and pallas-traverse 1.4.0 and
`serde_json` 1.0.149 from the crates.io archives the root `Cargo.lock`
pins (SHA-256 checked), and changes them in two steps. Only the
firmware's own workspace uses the result; the Pi build keeps the crates.io
versions.

1. **Mechanical, pallas only**: each crate root becomes `#![no_std]` with
   `extern crate alloc`; every `std::` path goes to a module re-exporting
   the same items from `core` and `alloc`; every file imports the `alloc`
   names `std` provided implicitly (`Vec`, `String`, `Box`, `ToString`,
   `ToOwned`, `vec!`, `format!`). The items are the same types, so this
   cannot change behaviour.
2. **Six hand patches**, `port/patches/<crate>.patch`:

| Crate | Change | Behaviour |
|---|---|---|
| pallas-codec | dependencies without `std` (`minicbor` with `alloc` instead of `std`, `hex`, `serde`, `thiserror`); drop the `HashMap` ↔ `KeyValuePairs` conversions; the debugging helper `SkipCbor` no longer prints | The conversions are removed API, unused by the decoder. `SkipCbor` is used nowhere in pallas. Decoding unchanged |
| pallas-crypto | dependencies without `std` | none |
| pallas-addresses | dependencies without `std` (`bech32` with `alloc`); a minimal `Cursor` replaces `std::io::Cursor` in the variable-length integer reader of pointer addresses | Equivalent. The crate's 20 tests pass on the patched copy, 8 of them on pointer addresses and that reader; with the cursor deliberately broken they fail. One difference: after a failed read `std` moves the position to the end, the new cursor leaves it; no caller reads the position after a failure |
| pallas-primitives | default feature `json` off (conversions to `serde_json` values); dependencies without `std` | Removed API, unused by the decoder |
| pallas-traverse | dependencies without `std` (`itertools` with `use_alloc`); `consumes()` de-duplicates inputs with a vector instead of a `HashSet` | Same result, first occurrence kept in order. The decoder never calls `consumes()`; not exercised by a test here (the crate's tests need block files its package does not ship) |
| `serde_json` | `preserve_order` (keys in insertion order) no longer requires `std`; its map hashes keys with FNV-1a instead of a randomly seeded hasher | Output order unchanged, covered by the identity check. A fixed hasher can be flooded with colliding keys; asset names are attacker-chosen, but at most a few hundred fit in 16,384 bytes |

None of the six changes what the decoder outputs; the identity check
above is the evidence for the paths the inputs exercise, the
pallas-addresses tests for pointer addresses.

The firmware also needs a panic handler and an allocator, which any
firmware has; with `panic = "abort"`, an allocation failure ends the
program.

## Reproduce

At commit `cf45d77` (the firmware, the port and the scripts named here
are not in later commits). From the repository root, on a machine with the board's ST-LINK attached
(the board is shared: the script holds `/tmp/air-gap-signer-board.lock`
on that host):

```sh
D=hardware/stm32-measurements/decoder-footprint

# no_std copies of pallas and serde_json (port/crates/, not committed)
nix develop -c $D/port/prepare-crates.sh

# the firmware image
(cd $D/firmware && nix develop ../../../.. -c cargo build --release)

# flash sizes, with and without the decoder
nix develop -c $D/scripts/flash-size.sh

# flash, run, collect the report (BOARD_HOST defaults to sesimbra;
# BOARD_PROBE_AS_ROOT=1 where the probe's USB device is root-only)
BOARD_PROBE_AS_ROOT=1 $D/scripts/run-on-board.sh \
  $D/firmware/target/thumbv8m.main-none-eabihf/release/decoder-footprint-firmware report.log

# byte-for-byte comparison with the Pi path
nix develop -c just build-wasm
nix develop -c $D/scripts/compare-with-pi.sh report.log
```

`run-on-board.sh` runs probe-rs 0.32.0 from
`nix build nixpkgs#probe-rs-tools`, as
`probe-rs run --chip STM32H573II --no-location --disable-progressbars`.
It writes only the flash pages of the image: no option bytes, no
protection or TrustZone settings, no full erase.

The generated inputs:

```sh
cargo run -p decoder-footprint-reference --bin size-limit-tx -- \
  interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor $D/inputs/size-limit-16384.cbor 16384
cargo run -p decoder-footprint-reference --bin deep-nesting-tx -- \
  datum interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor $D/inputs/deep-datum-2500.cbor 2500
# likewise metadata, and sizes 6000 and 16384
# at the nesting limit and one over (whole transaction 256 and 257)
for l in 250 251; do cargo run -p decoder-footprint-reference --bin deep-nesting-tx -- \
  datum interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor $D/inputs/deep-datum-levels-$l.cbor levels=$l; done
# likewise metadata levels=254 and 255, native levels=253 and 10001
# embedded CBOR under another tag: datum levels=251 tag=25 and tag=0,
# datum sizes 6000 and 16384 with tag=25, reference levels=249, 251 and 9929 with tag=25
```

The fuel of each input on the Pi path (section [Fuel](#fuel)): `wasm-fuel`
makes the sandbox's calls with far more fuel than the sandbox has and
prints what each used and whether the calls completed or a trap stopped
them, next to what the real sandbox did with it (`reviewed`, `refused` or
`exhausted`); it exits 1 if the two disagree about the budget.

```sh
nix develop -c just build-wasm
nix develop -c cargo run --release -p decoder-footprint-reference --bin wasm-fuel -- \
  target/wasm32-unknown-unknown/release/cardano_tx.wasm \
  firmware/stm32-decoder/inputs/*.cbor $D/inputs/*.cbor interpreters/cardano-tx/tests/fixtures/*.cbor
```

The walk alone was measured with a module that exports the same calls
and only runs `nesting::exceeds::<256>` (built once for the measurement,
not committed); the module before the check is `cardano_tx.wasm` built
at `0d44d71` (sha256 `987c7ad3…`), with the check at `35a2c49`
(`cdf98250…`, unchanged by the repair).

The mainnet survey behind the bound (network access to the public Koios
API; the report's two runs used tips 14,285,701 and 14,285,728, and a
different tip draws different blocks):

```sh
py="nix shell nixpkgs#python3 -c python3 -I"
$py $D/survey/nesting_survey.py seed59 59 600 150 300
$py $D/survey/nesting_survey.py seed60 60 2500 0 0
cat seed59/results.jsonl seed60/results.jsonl > all.jsonl
$py $D/survey/summarize.py all.jsonl   # summary-2026-12-04.txt
```

## Inputs

| File | SHA-256 |
|---|---|
| `interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor` | `ab433d517de8951b158d940d3c3a37acedefd944777f2e61b2273d39a0d1d179` |
| `interpreters/cardano-tx/tests/fixtures/46581875a39e.cbor` | `3949213138946d00c0ea9f6a3b57b7ab31881dac18f74e524f80e62bca1c1c83` |
| `interpreters/cardano-tx/tests/fixtures/9d9da28fdba6.cbor` | `63afccb64cf71432ceea47fd7995486eb70843ffffff871e477289bde6b8b328` |
| `interpreters/cardano-tx/tests/fixtures/f7f38dff538e.cbor` | `0c2380f30bafc56f07f4f3e72dae82a7d8bfc32ec96947a59539e9d94c72ebd1` |
| `inputs/size-limit-16384.cbor` | `062fee3c00d755ae48487036d1052ad3d39e92abb3c1c3af1b00d2380cc8f165` |
| `inputs/not-a-transaction.cbor` (the 17 bytes `not a transaction`) | `e2e27fd985c49f132e70acb2b3cf780cc2cbd0ccc5124145ab0a6a70d04fff29` |
| `inputs/deep-datum-2500.cbor` | `2817acb2fb50b4f1efb5dc1f1b62c4f1772a7b27f5ba97b0536a102c5c3bd1cc` |
| `inputs/deep-metadata-2500.cbor` | `cc054d85bace7298f9343fcbccb324617f48af5e0868637d973b4974c0e36942` |
| `inputs/deep-datum-6000.cbor` | `842ea61879fe19556d3aee984fd6c017dde0228fd8674a65000db971e8f30837` |
| `inputs/deep-metadata-6000.cbor` | `ebbf313cec741838103bf917f66789794e8a3a473ce49be8e04c8e6a5ad010cc` |
| `inputs/deep-datum-16384.cbor` | `090eff8204fbb7f78d7312da8a62a4a327549e289beac3007b65e2c83d7ba8ee` |
| `inputs/deep-metadata-16384.cbor` | `3f9e4bb589a44f44f8b99f61b95c22e43504da00565c8c8043a939062ff0d94e` |
| `inputs/deep-datum-levels-250.cbor` | `802bec4f83fdf663fabd78d1d3a14aaf15f47d751c6c5a256e92ab150247568a` |
| `inputs/deep-datum-levels-251.cbor` | `237910c2bec5a57c591d44aebe5b763bcf13eeaac4e53eab789e9ebcece0ddca` |
| `inputs/deep-metadata-levels-254.cbor` | `6460d9ebee7fa7dfd340d45ca199e2c47b92710262db5302dba8ecb23f74169f` |
| `inputs/deep-metadata-levels-255.cbor` | `4bd31b4c643b65ac1c2db9a7e7508c230e7b8cceebda4ad796a53d55ce29828e` |
| `inputs/deep-native-levels-253.cbor` | `c0c26a6dc7ac61759ac610e9cad926422326a1a124c630d4d5e031f9fa8a25de` |
| `inputs/deep-native-levels-10001.cbor` | `e939308db092e0249ce44c9a7be57886abde7997162376c40360a84195a21f8e` |
| `inputs/deep-datum-levels-251-tag-25.cbor` | `c9fd160c32362f7c29b595e2ce4993380f1e5a19f139084b4df21af603735d4d` |
| `inputs/deep-datum-levels-251-tag-0.cbor` | `0c9e8239b1d89651d9683b8b7a0663af993017cbb41005f6f87ad0ada0e44d35` |
| `inputs/deep-reference-levels-249-tag-25.cbor` | `12d3b8f59925224c4c24280f1a74e292c5e1815ebebfe746854f9500afe85e4d` |
| `inputs/deep-reference-levels-251-tag-25.cbor` | `ccc3e322af637d4feeee6fc3f21d59b2ae9c73f0f895504de0973a54acc001ab` |
| `inputs/deep-reference-levels-9929-tag-25.cbor` | `4f2ac5f6c353cdcae84929807f49023d12d3f103015145168d6f706e27ff9269` |
| `inputs/deep-datum-6000-tag-25.cbor` | `6f8e42196a07b31bd2031436cbec3ba409b320df57e7215bc2fbdbd4decffa0d` |
| `inputs/deep-datum-16384-tag-25.cbor` | `c79b56b0567ca04fb06fdfc1b3f5ec04952e9dd7fcc53c1da148b711cb1653b6` |

The four fixtures are public mainnet transactions (their names are the
start of their transaction IDs); every other input is derived from
`0a0f9d4c3b15` by the tools above. No keys are involved.

## Not verified

- **250 MHz.** Times are measured at 32 and 64 MHz only.
- **RAM size from the datasheet.** 640 KiB comes from the probe-rs target
  description and from the firmware using memory up to the top of that
  range; the ST datasheet was not consulted. The flash size and device
  identity are read from the chip.
- **Worst cases other than nesting.** Stack and heap hold for the inputs
  above. Transactions full of certificates, governance proposals, or many
  tiny assets were not tried and may cost more.
- **Allocator.** The heap high-water is for a first-fit allocator with
  nothing else allocating; another allocator, or a firmware that
  allocates around the decoder, changes it.
- **The rest of the firmware.** USB, display, secure-element channel and
  signing add their own flash and RAM; not measured here. The firmware
  ran as a plain application loaded by the debugger, without Secure
  Manager or TrustZone.
- **Thresholds without the bound.** The nesting depth where the board
  stopped (between 1,047 and 4,541 levels) and where the Pi's fuel ran out
  (between 4,541 and 7,541) were not located precisely; the bound now
  refuses both long before.
- **Worst case under the limit.** At 256 levels the board was measured
  with lists of one element (datum, metadatum) and a chain of `all`
  scripts. A transaction that is both 256 levels deep and wide at every
  level, up to 16,384 bytes, was not tried.
- **Byron addresses.** An address's bytes are CBOR too, decoded by
  pallas into fixed-shape types (unknown attributes are refused), so
  they cannot nest without bound and the check does not open them. Read
  in the pallas 1.4 source, not tested.
- **The Pi itself.** The Pi path is the signer's sandbox and the native
  `conway_preview`, run on the development host; the refusal text on the
  Pi's screen follows from its display code, not from a run on a Pi.
- **The Pi's time at 16 million fuel.** Fuel is the same on any host;
  the 2.0 to 2.8 ms per exhausted call are the development host's. On a
  Pi it will be longer, by a factor not measured.
- **The walk's costliest shape.** 288 fuel per byte is the most found
  over about thirty hand-made shapes, not a proven maximum; the budget
  allows up to 366.
- **Not in CI.** CI runs `just ci`, which builds neither this firmware nor
  the port; a pallas upgrade can break the port unnoticed.
