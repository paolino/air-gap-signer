# Streaming transaction decoder

**Status: design, waiting for approval.** Nothing on this page is built
yet. Figures marked *estimate* are to be measured by the implementation;
the rest is measured or read from the code, with the source named.

## Who this is for

The person holding the signer sends it a Cardano transaction over USB.
Before anything is signed, the signer shows what the transaction does, or
refuses it and says why. On the STM32H573 board that must hold for every
transaction the network itself would carry, up to 16,384 bytes: the
board shows the review or refuses, and never stops for lack of memory.
Today it can stop: one output carrying 3,805 one-byte asset names
(11,999 bytes) exhausts its 576 KiB heap
([issue 64](https://github.com/paolino/air-gap-signer/issues/64),
[firmware report, Heap](stm32-decoder-firmware.md#heap)).

This page is also for anyone building a review for a small device: the
method below makes the memory a decoder needs depend on how deeply the
input nests and on the largest input accepted, and on nothing the sender
can multiply, such as the number of assets or outputs.

```mermaid
flowchart LR
    stick["transaction<br/>at most 16,384 bytes"] -->|"same bytes"| pi["Raspberry Pi<br/>WASM sandbox, native preview"]
    stick -->|"same bytes"| board["STM32H573 board<br/>firmware"]
    pi -->|"review text or refusal reason"| same{"byte for byte<br/>the same"}
    board -->|"review text or refusal reason"| same
```

## Decisions

| Question | Chosen | Rejected | Why |
|---|---|---|---|
| How to bound memory | a decoder that builds no decoded transaction and no review in memory: it checks the transaction, then writes the review text to a sink | a limit on the number of assets, checked before decoding | operator, 2026-12-05: "a streaming decoder is a saner approach and knowledge to capitalize". A count limit leaves every other count (outputs, certificates, withdrawals) to be found and limited one at a time |
| Review format | the review text stays byte for byte what `describe` gives today, for every transaction both accept | a new format | the Pi's display code, the board comparison and the tests read it unchanged; the differential test can then demand equality, the strongest check available |
| What differs from today | only refusals: transactions today's decoder shows but the ledger would refuse, or whose review hides part of what the ledger reads | showing them | a refusal costs availability; showing something other than what the ledger acts on costs the user's money |
| Order of work | check the whole transaction first, then write the review | write while checking | a refusal can then never leave half a review behind, on any sink |
| Passes over the input | four bounded passes over the receive buffer, each front to back: size, nesting, grammar, review | one pass | the review shows fields in a fixed order (fee before inputs before outputs) while the transaction's body map may list them in any order, and the validity dates need the network of all outputs; the input is already in RAM on every target |
| Eras | Conway only, the ledger's current era | every era pallas decodes (Byron, Shelley to Mary, Alonzo, Babbage) | the network accepts only Conway transactions now; each further era is a further grammar to keep faithful |
| Witness set and auxiliary data | read and checked against the Conway grammar, not shown | skipped as opaque CBOR | the ledger reads them; reading them too keeps "both refuse" and "both accept" aligned with pallas, so the differential test needs no allowance for them |
| Duplicate map keys | refused, found with a table of key positions sorted in place | merged as today; a hash set; rescanning the map for each key | merging hides values (measured below); a hash set's size grows with the count; rescanning costs quadratic time, tens of seconds on the board for 16,384 bytes |
| The nesting check | kept as it is, run before the grammar | folded into the grammar pass | its refusals are measured on both signers (issue 59); merging would change what it counts |
| Today's decoder | deleted from the production paths; pallas stays as a dev-dependency, the oracle of the differential test | kept as a second path | the swap rule: one decoder in production |

## What the review contains

Unchanged. The review is one JSON object; its keys come in this order,
each present only as stated. Every value is a string, so no number
formatting is involved.

| Key | Present | Value |
|---|---|---|
| `era` | always | `"conway"` |
| `network` | body field 15 present | `"testnet"` (0) or `"mainnet"` (1) |
| `fee` | always | lovelace as ADA, six decimals: `"0.170000 ADA"` |
| `valid_from` | body field 8 present | `"2026-11-25 15:57:45 UTC (slot 204055974)"` when every Shelley output pays to mainnet and the slot is a Shelley-era one, else `"slot 204055974"` |
| `valid_until` | body field 3 present | as `valid_from` |
| `inputs` | always | list of `"<transaction id hex>#<index>"`, in transaction order |
| `outputs` | always | list of objects, in transaction order: `address` (bech32; Byron addresses in base58), `ada`, then `assets` (`{policy hex: {name: quantity}}`, a name that is printable ASCII shown as `text (hex)`) when any, `datum_hash` or `inline_datum` (hex of the datum's CBOR) when any, `reference_script: "present"` when any |
| `mint` | body field 9 present | as `assets`, quantities signed |
| `withdrawals` | body field 5 present | `{reward account bech32: ADA}`, sorted by the account's bytes |
| `certificates` | body field 4 present | one `"Conway"` per certificate (see below) |
| `collateral` | body field 13 present | as `inputs` |
| `reference_inputs` | body field 18 present | as `inputs` |
| `required_signers` | body field 14 present | list of key hash hex |
| `tx_id` | Conway preview only (`conway_preview`) | blake2b-256 of the body bytes, hex |

Strings are escaped as `serde_json` escapes them: an asset name may hold
`"` and `\`, written `\"` and `\\` (measured: a name `a"b\` gives
`"a\"b\\ (6122625c)"`).

**How the Pi consumes it.** Both Pi paths parse the text with
`serde_json` and flatten it with `signer_core::display::json_to_lines`
into the review tree (`crates/signer-pi/src/flow.rs`): the WASM path
from the module's output, the native Conway preview from
`cardano_tx::conway_preview`. Both keep their interface, so
`crates/signer-pi` and `crates/signer-core` need no change for the
format. The Pi holds the review tree in its own memory, which is not
bounded here: what is bounded is the decoder, inside the sandbox and on
the board.

**What the review does not show, unchanged by this work.** Every
certificate is shown as `Conway`, whatever it does: `cert_name` prints
the first word of pallas's debug form, which is the era wrapper
(measured: a stake registration gives `["Conway"]`). Body fields 7, 11,
16, 17, 19, 20, 21 and 22 (auxiliary data hash, script data hash,
collateral return, total collateral, votes, governance proposals,
treasury value, donation) and the metadata are read but not shown.
Keeping the text identical means keeping both; each is a separate defect
of the review, to be filed and fixed on its own once the streaming
decoder has replaced today's, where the change is a few lines of output.

## How the decoder reads a transaction

```mermaid
flowchart TB
    buffer["receive buffer<br/>the transaction's bytes"] --> size{"at most<br/>16,384 bytes?"}
    size -->|no| refuse["refusal: one reason,<br/>nothing written to the sink"]
    size -->|yes| nest{"nesting walk:<br/>at most 256 levels?"}
    nest -->|no| refuse
    nest -->|yes| grammar{"grammar pass:<br/>Conway transaction?"}
    grammar -->|no| refuse
    grammar -->|"yes: field positions,<br/>body range, network"| review["review pass:<br/>fields in review order"]
    review -->|"text, a piece at a time"| sink["sink: WASM output buffer,<br/>Pi string, board debug channel"]
    grammar -->|"body range"| id["transaction id:<br/>blake2b-256 of the body bytes"]
```

1. **Size.** Longer than 16,384 bytes, Cardano mainnet's `maxTxSize`:
   refused, on every target. Today only the board refuses
   (`over-size-16385` is shown by the Pi), and the Pi's fuel budget
   already assumes the bound (`FUEL_LIMIT`, issue 67).
2. **Nesting.** `check_nesting`, unchanged (issue 59).
3. **Grammar.** One walk, front to back, that checks the whole
   transaction against the Conway grammar (below) and records, in a fixed
   table, where each body field's value starts, the body's byte range,
   and the network of the outputs (for the validity dates). Nothing is
   written yet.
4. **Review.** For each review key in order, the walk jumps to the
   recorded position and writes that field's text to the sink. The input
   is known to be well formed, so this pass cannot refuse; it can only
   find the sink full (see [Sinks](#sinks)).

The decoder needs no allocator: input is a byte slice, output goes to a
sink, and the state is a fixed workspace.

## Faithful to the ledger

The rule: **the decoder may refuse what the ledger accepts, never show
other than what the ledger reads.** A refusal costs availability on a
transaction no honest wallet produces; a review that differs from the
ledger's reading lets the user approve something they did not see.

### What today's decoder accepts

Measured with `cardano_tx::describe` at `cf45d77` on transactions built
by hand (one input, one output, a fee,
an empty witness set, `true`, null auxiliary data, then each change; each
case becomes an input of the differential test):

| Change | Today | Conway ledger | Streaming decoder |
|---|---|---|---|
| one byte after the transaction | shown, the byte ignored | refused: bytes left over | refused |
| body key 2 (fee) twice, 170,000 then 999 lovelace | shown, fee `0.000999 ADA` | one value or refused; not known which | refused |
| body key 99 | shown, the field ignored | refused (`invalidField`, `Conway/TxBody.hs`) | refused |
| body key 6 (pre-Conway protocol update) | shown as `conway`, ignored | refused, as above | refused |
| asset name `A` twice in a policy, quantities 1 and 2 | shown once, quantity 2 | one value or refused | refused |
| a policy twice, holding `A`: 1 then `B`: 2 | shows only `B`: 2; `A` is hidden | one value or refused | refused |
| asset quantity 0 in an output | shown, `"0"` | refused: an output quantity is a positive coin (Conway grammar) | refused |
| a certificate | shown as `Conway` | read | shown as today |
| transaction array of 5 items | shown, the fifth ignored | refused: a transaction has 4 | refused |
| transaction as an indefinite-length array | shown | accepted | accepted |
| fee written in 9 bytes (`1b 00…05`) | shown | accepted | accepted |
| no inputs | shown, `"inputs":[]` | decoded, then refused by the ledger's UTXO rule (`InputSetEmptyUTxO`) | refused |
| network id 7 | refused | refused | refused |
| witness set key 99 | shown | not in the grammar (keys 0 to 7); the witness decoder is Alonzo's, not at hand | refused |
| witness set an integer | refused | refused | refused |

"One value or refused; not known which": the ledger's source at hand
(`cardano-ledger-conway` 1.23) does not include the map decoder of
`cardano-ledger-binary`; either way a refusal is safe, and the mainnet
run below shows whether any real transaction has such a duplicate. The
ledger rows marked refused are read from `cardano-ledger-conway` 1.23
(`TxBody.hs`: unknown body keys, and certificates, withdrawals, mint,
collateral, required signers, reference inputs, votes and proposals that
must not be empty; the donation must be positive) and its Conway CDDL.

### The grammar

The decoder checks the transaction against the Conway CDDL of
`cardano-ledger-conway` 1.23: `[body, witness set, bool, auxiliary data
or null]`, the body map with keys 0 to 22 less 6, 10 and 12, outputs in
either form, values, certificates, votes, proposals with protocol
parameter updates, witness sets, Plutus data, native scripts and
metadata. The parts are checked the way the ledger decodes them, beyond
what pallas checks:

- byte strings that the ledger reads as fixed-size hashes (transaction
  ids, policies, key hashes) have that size; asset names at most 32
  bytes; Plutus bytes and metadata strings at most 64 bytes per chunk;
- an output address is a payment address: Shelley header types 0 to 7
  of exactly their length (pointer addresses with minimal variable-length
  integers), or a Byron address whose CBOR is canonical and whose CRC32
  matches, with attributes no larger than the ledger allows in an output
  (64 bytes, `OutputBootAddrAttrsTooBig`); a reward address (types 14,
  15), which pallas shows as `stake1…`, is refused as an output address;
- a reward account in withdrawals is header type 14 or 15, 29 bytes;
- sets and maps that the ledger requires to be non-empty are non-empty,
  and there is at least one input (a ledger rule rather than the
  grammar: a transaction without inputs can never be accepted);
  quantities that must be positive or non-zero are;
- integers fit the ledger's range (an output quantity a 64-bit unsigned,
  a mint quantity a 64-bit signed and not 0).

Each of these is a refusal class with its own reason, so the
differential test can tell them apart (see [Testing](#testing)).

### Duplicate keys

Refused in every map the grammar types by key (the body, outputs in map
form, multi-asset values at both levels, mint, withdrawals, votes, the
witness set, auxiliary data, the metadata labels, protocol parameter
updates). Plutus data maps and metadatum maps are lists of pairs in the
ledger and keep their duplicates, as there.

Keys of small fixed sets (the body's 20 keys, the witness set's 8) are
checked with a bit per key. The other maps record each key's position in
the key table; when the map ends, its positions are sorted in place by
the key's decoded bytes (not its encoding: `41 61` and `58 01 61` are
the same name) with `core`'s `sort_unstable_by`, worst case
O(k log k) whatever the keys, and equal neighbours refused. A nested
map's positions sit above its parent's in the table and are dropped when
it ends, so the table holds at most one entry per key of the whole
transaction. Withdrawals are shown sorted by account (as pallas sorts
them): the review pass sorts their positions the same way and writes in
that order.

The table replaces the map the review builds today, and with it the
fixed hasher: colliding asset names cost what other names cost (today
up to 18 times the time, 5.32 s on the board,
[The fixed hasher](stm32-decoder-firmware.md#the-fixed-hasher)).

### Indefinite lengths, unknown fields, trailing bytes

- **Indefinite-length arrays and maps** are accepted wherever the
  grammar allows a list or a map, as by the ledger and pallas; real
  transactions use them (Plutus data lists are commonly written so).
  **Indefinite-length byte and text strings** are accepted only for
  Plutus bytes and metadata strings, chunk by chunk; where the ledger
  reads a hash, an address, an asset name or a script, a definite length
  is required (pallas requires one there too).
- **Unknown fields** (a body, output, witness set or auxiliary data key
  the grammar does not list) are refused: the user would not see them.
- **Trailing bytes** after the transaction are refused.
- **Non-shortest integer and length encodings** are accepted, as by the
  ledger and pallas, except inside a Byron address, whose bytes are
  shown as they are and must therefore be the canonical form pallas
  shows.

## Signing: the body range and the transaction id

The grammar pass records where the body (the transaction's first item)
starts and ends in the buffer. The transaction id is blake2b-256 over
those bytes, computed over the buffer in place (`blake2`, already a
workspace dependency, needs no allocator). `conway_preview` returns the
range and the id as today; `crates/usb-pack` needs the range only. No
re-encoding is involved, so the bytes hashed are the bytes sent: today's
`decode_conway` reaches the same range by decoding with pallas's
`KeepRaw` and checking the slice against the input.

## Memory and time

Constants are for a 32-bit target. Each line is checked by a test that
must be seen to fail (see [Testing](#testing)).

| Part | Size | Bound by |
|---|---:|---|
| nesting walk frames | 256 × 12 = 3,072 B, stack | depth (issue 59, unchanged) |
| grammar walk frames for Plutus data, native scripts and metadata | 256 × 12 = 3,072 B, workspace | depth: the only recursive parts of the grammar, walked with an explicit stack |
| fixed grammar (transaction → body → proposals → protocol parameters → cost models) | about 12 calls deep; *estimate* at most 4 KiB of stack | the grammar, not the input |
| key table | 8,192 × 2 = 16,384 B, workspace | input size: every map key with its value takes at least 2 bytes, so 16,384 bytes hold fewer than 8,192 keys |
| body field table, network, body range | under 128 B | fixed |
| Byron address digits | 2 × 160 B | the ledger's limit on a Byron output address |
| heap | 0 | no allocator is used |

So, as a formula: **stack ≈ C + 256 × 12 B; workspace = 16,384 B + 256 ×
12 B + a few hundred bytes; heap 0**, with C the fixed grammar's frames,
measured on the board. The bound does not grow with assets, outputs,
certificates or any other count. Against today's board: 577,808 bytes of
heap for 3,483 assets, and no bound at all for 5,200.

**Time:** the size, nesting and review passes are linear in the input;
the grammar pass is linear plus, for each checked map of k keys,
O(k log k) comparisons of at most 32 bytes: at most about 8,192 × 13
comparisons over a whole transaction. A Byron address costs the square
of its length to write in base58, at most about 120 bytes. *Estimate*:
under today's 110 ms for the 16,384-byte transaction at 64 MHz, with no
input slower than a few times an ordinary one; measured on the board in
the final report.

## Sinks

```mermaid
flowchart LR
    decoder["review pass"] -->|"write(text) or Full"| sink(("Sink"))
    sink -->|"in the sandbox"| wasm["Pi, WASM module:<br/>fixed output buffer,<br/>returned with its length"]
    sink -->|"on the Pi, std feature"| native["Pi, native preview:<br/>a String, parsed by serde_json"]
    sink -->|"in the firmware"| board["board: debug channel,<br/>printed as written"]
    sink -->|"to measure"| count["tests and board:<br/>a counter of bytes"]
```

The decoder writes through one interface: `write(&mut self, text:
&str) -> Result<(), Full>`. A refusal is a value carrying a static reason
and the byte position where the input went wrong, formatted without
allocation.

- **Pi, WASM module.** The ABI is unchanged (`alloc`, `interpret`,
  `interpret_error`, length-prefixed output): `interpret` writes into a
  static output buffer and returns it. The buffer is sized by a bound on
  the review: the text a construct produces is at most about 4.7 times
  its bytes (*estimate*, worst so far a one-byte asset name `"` with
  quantity 1: 3 bytes become `"\" (22)":"1",`, 14), so 16,384 bytes give
  at most about 77 KB; the implementation derives the bound per
  construct and tests the worst ones against it.
- **Pi, native preview.** A `String` sink; `conway_preview` parses it
  with `serde_json` as today. Only the `std` feature has this sink.
- **Board.** The firmware prints the review over the debug channel as
  it is written: no buffer at all. The signer's display, later work, can
  do the same: the review is a function of the receive buffer, so a page
  of it can be written again whenever the user moves, without keeping
  the review.
- **When the review is larger than a buffer.** The write returns `Full`
  and the decoder refuses with `the review is longer than N bytes`;
  nothing is shown, since the pass started only after the whole
  transaction was checked and a buffer sink is shown only when the pass
  ends. The bound above makes this impossible for the WASM buffer; a test
  with a deliberately small buffer shows the refusal.

## Retiring today's decoder

The streaming decoder replaces, in the same change:

- `describe`, `decode_conway`, `conway_preview` and the `serde_json`
  value building in `interpreters/cardano-tx/src/lib.rs`; `describe`
  and `conway_preview` keep their names over the new decoder, the first
  returning the review text, the second as today;
- the crate's dependencies on pallas (all four crates) and, without the
  `std` feature, on `serde_json` and `hex`; the `alloc` feature;
- for the firmware, its `[patch.crates-io]` section and the `no_std`
  port of pallas and `serde_json` it exists for
  (`hardware/stm32-measurements/decoder-footprint/port/`), whose only
  other user is the footprint measurement's own firmware (see
  [Decisions needed](#decisions-needed)); the firmware's allocator stays
  only to count, and show, zero allocations.

pallas stays as a dev-dependency of `interpreters/cardano-tx`: today's
`describe`, moved unchanged into the tests, is the oracle of the
differential test and nothing else.

## Testing

Tests come first: each is committed failing, for the reason it states,
before the code that makes it pass.

- **Differential, against today's decoder.** For every input, either
  both review and the texts are equal byte for byte, or the streaming
  decoder refuses with a reason of one of the refusal classes above and
  a check independent of it confirms the class (for a duplicate, a plain
  CBOR walk in the test finds the two keys), or both refuse. Any other
  outcome fails, including the decoder reviewing what today's refuses.
  Inputs:
  - the four decoder fixtures, the Pi's preprod fixture and both board
    corpora (`firmware/stm32-decoder/inputs`,
    `hardware/stm32-measurements/decoder-footprint/inputs`): 49 inputs;
  - every prefix of each fixture (2,244 inputs), and each byte of each
    fixture replaced in turn by 8 values (17,952), with the probe
    changes in the table above: enumerated, not random, so a run is the
    same every time;
  - a mainnet sample: about 50,000 transactions, every transaction of
    randomly drawn blocks (the sampler of the nesting survey, seeds and
    tip recorded), read from the public Koios API. Mainnet is also a
    ground truth: every Conway-era transaction in it was accepted by the
    ledger, so a refusal of one is a decoder that is too strict, and
    fails the run. The transactions are not committed (about 60 MB);
    their ids and SHA-256 are, with the run's tally per class. A
    committed subset of about 200, chosen so that every review field
    and every certificate kind found occurs, runs in CI.
- **Memory bound.** On the host, a counting allocator shows zero
  allocations over every input above, and the workspace's sizes are
  constants checked at compile time. On the board, the heap ladder up to
  5,200 assets (16,382 bytes) and the 256- and 257-level inputs, the
  colliding-name inputs and the whole firmware corpus: each reviewed
  identically to the Pi or refused with a reason, none stopping, stack
  and heap stated per input against the formula.
- **Review size.** The worst constructions per kind, measured against
  the WASM buffer's bound.
- **Controls.** Each check is shown to fail: the comparison with one
  byte of a review changed, the allocation test with one allocation
  added, the duplicate check with the sort skipped.

## Reusable outside this project

- **Check, then write.** A review written only after the whole input
  is checked never shows half of something refused, and needs no
  buffer.
- **Recompute instead of storing.** With the input in memory, any part
  of the review can be written again on demand; a display needs a
  position, not the review.
- **Memory bound by the input bound.** Where something must be
  remembered per item (here, map keys to find duplicates), a table sized
  by the largest accepted input is a constant, unlike a structure that
  grows with what the sender chooses to repeat.
- **The pieces have no Cardano knowledge below the grammar**: the CBOR
  reader, the nesting walk, the bech32 and base58 writers and the sorted
  key table are separate modules a hardware wallet for another chain
  could take as they are.
- **A legacy decoder as an oracle, mainnet as ground truth.** The old
  decoder bounds what the new one may show; transactions the network
  accepted bound what it may refuse.

## Decisions needed

Outside the files this work owns:

- `crates/usb-pack`: its two calls to `decode_conway` become the new
  body-range function, and its signed-transaction test reads the witness
  set with pallas directly (a dev-dependency on `pallas-primitives`).
- `hardware/stm32-measurements/decoder-footprint/port/` and the
  footprint measurement's firmware: with the decoder free of pallas, the
  port has no use but to rebuild that measurement as it was. Delete both
  (the report keeps the figures, and git the code), or keep the firmware
  pinned to the commit it measured.
- The committed mainnet subset: about 200 transactions, a few hundred
  kilobytes.

## Not verified

- The ledger's handling of duplicate keys and duplicate body fields,
  and of indefinite-length strings, is read from the CDDL and the Conway
  body decoder only; the mainnet run is the evidence that no accepted
  transaction is refused.
- The stack constant C, the time, the review-size factor and the Byron
  address bound are estimates until measured.
