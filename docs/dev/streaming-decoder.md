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
| Review format | the review text stays byte for byte what `describe` gives today, for every transaction both accept, ordering included | a new format | the Pi's display code, the board comparison and the tests read it unchanged; the differential test can then demand equality, the strongest check available |
| What differs from today | refusals of what the ledger refuses, or of what today's review shows other than the ledger reads it; and the one place today's decoder computes a wrong value (a validity slot near the 64-bit limit, [issue 70](https://github.com/paolino/air-gap-signer/issues/70)) | showing them | a refusal costs availability; showing something other than what the ledger acts on costs the user's money |
| Order of work | check the whole transaction first, then write the review | write while checking | a refusal can then never leave half a review behind, on any sink |
| Passes over the input | four passes over the receive buffer: size, nesting, grammar, review | one pass | the review shows fields in a fixed order (fee before inputs before outputs) and assets sorted, while the transaction may list them in any order, and the validity dates need the network of all outputs; the input is already in RAM on every target |
| Eras | Conway only, the ledger's current era | every era pallas decodes (Byron, Shelley to Mary, Alonzo, Babbage) | the network accepts only Conway transactions now; each further era is a further grammar to keep faithful |
| How much is read to the ledger's rules | everything the signature covers and the review depends on: the body, and the datums and scripts inside its outputs, except the bodies of Plutus scripts | also the witness set and the auxiliary data | the witness set is not signed by the user's key; the auxiliary data is covered only through its hash and never shown; and part of what the ledger checks there (Plutus scripts deserialised and deduplicated by hash) no signer can check |
| Duplicate map keys and set elements | refused, found with a table of item positions sorted in place | merged as today; a hash set; rescanning for each key | merging hides values (measured below); a hash set grows with the count; rescanning costs quadratic time, tens of seconds on the board for 16,384 bytes |
| Byron output addresses | at most 128 bytes, canonical CBOR, CRC checked; longer ones refused, a class checked against mainnet | the ledger's own limit, 862 bytes | the ledger's limit is reached only with attribute keys no Byron wallet wrote; 128 bytes holds every address with the two attributes Byron defines, and keeps base58 cheap (see [Byron addresses](#byron-addresses)) |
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
| `valid_from` | body field 8 present | `"2026-11-25 15:57:45 UTC (slot 204055974)"` when there is at least one Shelley output, every Shelley output pays to mainnet, and the slot is a Shelley-era one whose time fits 64-bit Unix seconds; otherwise `"slot 204055974"` |
| `valid_until` | body field 3 present | as `valid_from` |
| `inputs` | always | list of `"<transaction id hex>#<index>"`, in transaction order |
| `outputs` | always | list of objects, in transaction order: `address` (bech32; Byron addresses in base58), `ada`, then `assets` when any, `datum_hash` or `inline_datum` (hex of the datum's CBOR) when any, `reference_script: "present"` when any |
| `assets` | an output with assets | `{policy hex: {name: quantity}}`, policies sorted by their bytes, names within a policy sorted by their bytes (`A` before `AA` before `Z`); a name that is printable ASCII is shown as `text (hex)` |
| `mint` | body field 9 present | as `assets`, same order, quantities signed |
| `withdrawals` | body field 5 present | `{reward account bech32: ADA}`, sorted by the account's bytes |
| `certificates` | body field 4 present | one `"Conway"` per certificate, in transaction order (see below) |
| `collateral` | body field 13 present | as `inputs` |
| `reference_inputs` | body field 18 present | as `inputs` |
| `required_signers` | body field 14 present | list of key hash hex, in transaction order |
| `tx_id` | Conway preview only (`conway_preview`) | blake2b-256 of the body bytes, hex |

**The order of assets, mint and withdrawals is pallas's.** pallas 1.4
decodes them into `BTreeMap`s (`pallas-primitives`, `alonzo/model.rs`
and `conway/model.rs`: `Multiasset<A> = BTreeMap<PolicyId,
BTreeMap<AssetName, A>>`, `Withdrawals = BTreeMap<RewardAccount, Coin>`),
for outputs in either form, so the review lists them in byte order,
whatever their order in the transaction and whatever canonical CBOR
would say (measured: policies `06…` then `05…`, names `Z` then `AA`,
come out `05…` then `06…`, `AA` then `Z`; the corpus input
`most-assets-5999` lists its policies `3333…` down to `3330…` and is
shown `3330…` up). The review pass sorts them the same way (see
[How the review pass writes in order](#how-the-review-pass-writes-in-order)).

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
   refused with `the transaction is longer than 16384 bytes`, on every
   target (see [Sinks](#sinks) for how the Pi's module and the board
   reach the same line). Today only the board refuses
   (`over-size-16385` is shown by the Pi), and the Pi's fuel budget
   already assumes the bound (`FUEL_LIMIT`, issue 67).
2. **Nesting.** `check_nesting`, unchanged (issue 59).
3. **Grammar.** One walk, front to back, that checks the transaction as
   described under [Faithful to the ledger](#faithful-to-the-ledger) and
   records, in a fixed table, where each body field's value starts, the
   body's byte range, and the network of the outputs (for the validity
   dates). Nothing is written yet.
4. **Review.** For each review key in order, the walk jumps to the
   recorded position and writes that field's text to the sink. The input
   is known to be well formed, so this pass cannot refuse; it can only
   find the sink full (see [Sinks](#sinks)).

The decoder itself needs no allocator: input is a byte slice, output
goes to a sink, and the state is a fixed workspace.

### How the review pass writes in order

Assets, mint and withdrawals are written in byte order with the same key
table the grammar pass uses for duplicates (below), recomputed rather
than kept: for an output's assets, the pass pushes the position of each
policy, sorts those positions by the policy's bytes, and for each policy
in that order pushes its names' positions above them, sorts, writes, and
drops them. Mint and withdrawals the same. Duplicates were already
refused, so equal keys never meet here. The table holds at most one
entry per key of the transaction, as in the grammar pass. This makes the
review pass O(n log n), not linear (see [Memory and time](#memory-and-time)).

## Faithful to the ledger

The rule, in three parts:

1. **What is shown is what the ledger reads.** Where the two could
   differ, the decoder refuses.
2. **A transaction the ledger accepts is refused only in a listed
   class,** each class checked against mainnet, which is a record of
   what the ledger accepted.
3. **A transaction the ledger refuses may be reviewed only where its
   body is read exactly as shown:** a signature then commits to nothing
   the user did not see, and the ledger refuses the transaction anyway.
   The listed cases: content of the witness set and the auxiliary data,
   the bodies of Plutus scripts, and duplicates the ledger finds by an
   equality coarser than the decoder's (below).

The ledger here is `cardano-ledger-conway` 1.23 with the libraries it
builds on, read at the versions named: `cardano-ledger-binary` 1.9.1,
`cardano-ledger-alonzo` 1.17, `cardano-ledger-mary` 1.11,
`cardano-ledger-core` 1.21, `cardano-data` 1.2.4.1 and `plutus-core`
1.71, at protocol versions 9 to 11 (Conway on mainnet).

### What today's decoder accepts

Measured with `cardano_tx::describe` at `cf45d77` on transactions built
by hand (one input, one output, a fee, an empty witness set, `true`, null
auxiliary data, then each change; each case becomes an input of the
differential test):

| Change | Today | Conway ledger | Streaming decoder |
|---|---|---|---|
| one byte after the transaction | shown, the byte ignored | refused: bytes left over | refused |
| body key 2 (fee) twice, 170,000 then 999 lovelace | shown, fee `0.000999 ADA` | refused: a sparse record's key twice is `duplicateKey` (`Coders.hs`, `applyField`) | refused |
| body key 99 | shown, the field ignored | refused: `invalidField` (`Conway/TxBody.hs`) | refused |
| body key 6 (pre-Conway protocol update) | shown as `conway`, ignored | refused, as above | refused |
| asset name `A` twice in a policy, quantities 1 and 2 | shown once, quantity 2 | refused: maps from protocol version 9 refuse duplicate keys (`decodeMapLikeEnforceNoDuplicates`, `Decoder.hs`) | refused |
| a policy twice, holding `A`: 1 then `B`: 2 | shows only `B`: 2; `A` is hidden | refused, as above | refused |
| the same input twice | shown twice | refused: sets from protocol version 9 refuse duplicates (`decodeSetEnforceNoDuplicates`) | refused |
| asset quantity 0 in an output | shown, `"0"` | refused: `MultiAsset cannot contain zeros` (`Mary/Value.hs`) | refused |
| a policy holding no names | shown, `{}` | refused: `Empty Assets are not allowed` | refused |
| `[coin, {}]`: an empty multi-asset map | shown, no `assets` | accepted | accepted, no `assets` |
| one output of 1,882 names under 8 policies (`most-assets-5999`, the heap ladder's first rung) | shown by the board, the Pi out of fuel | refused: 44 × 1,882 + 28 × 8 = 83,032 > 65,535, `MultiAsset is too big to compact` | refused |
| a certificate | shown as `Conway` | read | shown as today |
| transaction array of 5 items | shown, the fifth ignored | refused: a transaction has 4 | refused |
| transaction as an indefinite-length array | shown | accepted | accepted |
| fee written in 9 bytes (`1b 00…05`) | shown | accepted | accepted |
| no inputs | shown, `"inputs":[]` | decoded, then refused by the ledger's UTXO rule (`InputSetEmptyUTxO`) | refused |
| network id 7 | refused | refused | refused |
| an enterprise address with network 2 (`62…`) | shown as hex | refused: a network is 0 or 1 (`word8ToNetwork`, `BaseTypes.hs`) | refused |
| a reward address as an output's address | shown as `stake1…` | refused: an output pays to a payment address | refused |
| witness set key 99 | shown | refused: `invalidField` (`Alonzo/TxWits.hs`) | refused |
| witness set an integer | refused | refused | refused |
| `valid_until` = 2<sup>64</sup> − 1 | debug build: panics; release build (WASM, board): `2020-06-07 21:44:50 UTC (slot 18446744073709551615)`, a wrong date | accepted | `slot 18446744073709551615` |

### What the grammar pass checks

To the ledger's decoding rules, refusing where the ledger refuses:

- **The transaction**: `[body, witness set, bool, auxiliary data or
  null]`, nothing after it.
- **The body**: a map with keys 0 to 22 less 6, 10 and 12, none twice;
  every field to the Conway CDDL, including the ones not shown
  (certificates in all 18 kinds, votes, governance proposals with their
  protocol parameter updates and cost models, collateral return, total
  collateral, treasury value, donation); certificates, withdrawals,
  mint, collateral, required signers, reference inputs, votes and
  proposals not empty; the donation positive (`Conway/TxBody.hs`); at
  least one input (a ledger rule rather than the decoder's: a
  transaction without inputs can never be accepted).
- **Sets** (inputs, collateral, required signers, reference inputs,
  certificates, proposals, pool owners, the committee members to remove):
  written with tag 258 or without, both accepted (`decodeSet`: "set tag
  258 is permitted, but not enforced"); no element twice (protocol
  version 9 on; ordered sets the same, `decodeOSet` in `cardano-data`).
- **Byte strings the ledger reads as hashes** (transaction ids,
  policies, key and script hashes) have their size, and a definite
  length; asset names at most 32 bytes.
- **Values**: an output's coin and quantities 64-bit unsigned, every
  quantity not 0, no policy without names; mint quantities 64-bit signed
  and not 0, mint not empty; each output's multi-asset, and the mint,
  small enough to compact: 44 × names + 28 × policies ≤ 65,535
  (`isMultiAssetSmallEnough`, applied by `decodeMultiAsset` in
  `Mary/Value.hs` at every protocol version, to outputs and to the mint
  alike). One output therefore holds at most 1,488 names under one
  policy; more are refused, which 16,384 bytes easily reach.
- **Output addresses**: a payment address. Shelley header types 0 to 7,
  network 0 or 1, exactly their length (pointer addresses with minimal
  variable-length integers, each fitting 64 bits); or a Byron address,
  see [Byron addresses](#byron-addresses). Reward addresses (types 14,
  15) and types 9 to 13 refused.
- **Reward accounts** (withdrawals, pool registration, proposals):
  header type 14 or 15, network 0 or 1, 29 bytes.
- **Datums and scripts in outputs**: an inline datum and a reference
  script are tag 24 around a byte string holding exactly one CBOR item
  (`#6.24(bytes .cbor …)`); another tag is refused, where pallas accepts
  any. The inline datum is Plutus data as `plutus-core` decodes it
  (`PlutusCore/Data.hs`): constructors tags 121 to 127, 1280 to 1400 and
  102; maps, lists, integers, and big integers as tag 2 or 3 around a
  byte string; byte strings, and big integers' byte strings, definite or
  indefinite, each chunk at most 64 bytes; nothing else (no text, no
  floats). A reference script is `[0, native script]` or `[1|2|3,
  bytes]`; native scripts to their grammar. The bytes of a Plutus script
  are not deserialised (rule 3).

**Only for shape** (rule 3), and why:

- **The witness set**: a map with keys 0 to 7, none twice; each value a
  list (tag 258 allowed) or, for redeemers, a list or a map, of
  well-formed CBOR items within the nesting bound. Its content is not
  checked: it is not signed by the user's key, nothing in it is shown,
  and part of what the ledger checks there (Plutus scripts deserialised
  and their duplicates found by script hash, `scriptDecoderV9` in
  `Alonzo/TxWits.hs`) no signer can repeat. Both redeemer forms are
  therefore accepted, as the ledger does until protocol version 12.
- **The auxiliary data**: a map, a list of two, or tag 259 around a map,
  holding well-formed CBOR within the nesting bound. The signature covers
  it only through the body's auxiliary data hash, and the review shows
  none of it; the ledger's metadata rules (a byte or text string at most
  64 bytes in all, `Metadata.hs`) are therefore not repeated.

### Duplicate keys and elements

Refused, with protocol version 9's rules, in the body (a bit per key),
the witness set (a bit per key), and, through the key table, in every
map and set the grammar pass reads to the ledger's rules: multi-asset
values at both levels, mint, withdrawals, the body's sets above, votes
at both levels (`voter`, then `gov_action_id`), cost models, the
treasury withdrawals of a proposal, and the committee members and terms
of a committee update. Plutus data maps keep their duplicates, as there
(a list of pairs).

**Equality is on decoded values, not on encodings.** Two keys are equal
when they decode to the same value: integers by value whatever their
width (`00` and `18 00`), byte strings by their bytes whatever their
header or chunking (`41 61` and `58 01 61`), arrays element by element
whether definite or indefinite (`82 …` and `9f … ff`), tags by number
and content. One comparator gives both equality and the sort order;
on byte strings that order is pallas's byte order, used for the review.
Where the ledger's equality is coarser than this one, the decoder can
accept a duplicate the ledger refuses: two pool registrations whose
margins are the same fraction written differently (`1/2`, `2/4`). Its
body is shown as it is read, so this falls under rule 3.

**How.** Each key or element position is pushed on the key table while
the map or set is walked; when it ends, its positions are sorted in
place with `core`'s `sort_unstable_by` (worst case O(k log k) whatever
the keys) and equal neighbours refused; then they are dropped. A nested
map's positions sit above its parent's. Every entry in the table stands
for at least 2 bytes of input (a map key and its value; a set element of
the sets above is at least a 28-byte hash), so a 16,384-byte transaction
never has 8,192 entries at once. Witness set elements, which can be a
single byte each, never enter the table.

The table replaces the map the review builds today, and with it the
fixed hasher: colliding asset names cost what other names cost (today
up to 18 times the time, 5.32 s on the board,
[The fixed hasher](stm32-decoder-firmware.md#the-fixed-hasher)).

### Indefinite lengths, unknown fields, trailing bytes

- **Indefinite-length arrays and maps** are accepted wherever the
  grammar allows a list or a map, as by the ledger and pallas; real
  transactions use them (Plutus data lists are commonly written so).
  **Indefinite-length byte strings** are accepted only inside Plutus
  data (byte strings and big integers), chunk by chunk, and in the
  witness set and auxiliary data, which are read for shape; where the
  ledger reads a hash, an address, an asset name or a script, a definite
  length is required (pallas requires one there too).
- **Unknown fields** (a body, output or witness set key the grammar does
  not list) are refused: the user would not see them.
- **Trailing bytes** after the transaction are refused.
- **Non-shortest integer and length encodings** are accepted, as by the
  ledger and pallas, except inside a Byron address, whose bytes are
  shown as they are and must therefore be the canonical form pallas
  shows.

### Byron addresses

The ledger refuses a Byron output whose `bootstrapAddressAttrsSize`
exceeds 64 (`OutputBootAddrAttrsTooBig`). That size counts only the
derivation path's payload and the values of attributes the ledger does
not parse (`cardano-ledger-core` `Address.hs`,
`bootstrapAddressAttrsSize`); it does not count CBOR framing, the network
magic, or the keys of unparsed attributes. In canonical CBOR, the longest
address it admits carries a 64-byte derivation path, the network magic,
and the 254 other attribute keys (0 and 3 to 255) with empty values:
862 bytes, 1,178 base58 characters (counted: map header 3, keys 0 and 3
to 23 two bytes each with their empty values, 24 to 255 three bytes
each, the derivation path 69, the magic 7, the root 30, type 1,
then tag 24, the byte string's header, the CRC). An address with only
the two attributes Byron defines, the derivation path at its 64-byte
limit and the network magic, is 119 bytes.

**Chosen:** at most 128 bytes, a refusal class (`a Byron address longer
than 128 bytes`) that the mainnet run checks: a refusal there of a
transaction the ledger accepted fails the run. It also requires
canonical CBOR (pallas shows the re-encoded address, so only then are
the bytes shown the bytes sent) and a matching CRC32.

**Writing it.** Base58 is computed in 32-bit limbs of five base-58
digits (58<sup>5</sup> < 2<sup>32</sup>), three input bytes at a time:
for 128 bytes, about 43 × 35 multiply-adds; the scratch is a copy of the
digits, 175 characters at most, in the workspace. At most 121 such
outputs fit in 16,384 bytes.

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
| grammar walk frames for Plutus data, native scripts, and the witness set and auxiliary data | 256 × 12 = 3,072 B, workspace | depth: the only recursive parts, walked with an explicit stack |
| fixed grammar (transaction → body → proposals → protocol parameters → cost models) | about 12 calls deep; *estimate* at most 4 KiB of stack | the grammar, not the input |
| key table | 8,192 × 2 = 16,384 B, workspace | input size, as above |
| body field table, network, body range | under 128 B | fixed |
| base58 digits of one Byron address | 176 B, workspace | the 128-byte Byron bound |
| decoder heap | 0 | no allocator is used |

So, as a formula: **stack ≈ C + 256 × 12 B; workspace = 16,384 B + 256 ×
12 B + about 300 B; decoder heap 0**, with C the fixed grammar's frames,
measured on the board. The bound does not grow with assets, outputs,
certificates or any other count. Against today's board: 577,808 bytes of
heap for 3,483 assets, and no bound at all for 5,200.

**Time.** The size and nesting passes are linear in the input. The
grammar pass is linear plus, for each checked map or set of k entries,
O(k log k) comparisons; the review pass is linear plus the same sorts
for each output's assets, the mint and the withdrawals. Each comparison
decodes two items' headers from the buffer and compares at most 32
bytes. Over a whole transaction both passes together sort fewer than
2 × 8,192 entries, about 2 × 8,192 × 13 ≈ 213,000 comparisons at most;
the costliest shapes are outputs and a mint each holding 1,488 names
under one policy (the compact limit; no name may repeat, so most are two
bytes long), sorted in both passes. The compact limit is counted while
the names are walked, so a larger multi-asset is refused before it is
sorted. Byron addresses add at most 121 × 1,505
multiply-adds. *Estimate*: under today's 110 ms for the 16,384-byte
transaction at 64 MHz, and under the Pi's 16,000,000 fuel with margin;
both measured on those worst shapes, and the fuel table of issue 67
rerun, in the final report.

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
  `interpret_error`, length-prefixed output), and so is
  `crates/signer-core`. `alloc(size)` still reserves `size` bytes on the
  module's heap, as today, whatever the size: it is the host's copy of
  the payload, not decoder state, and the sandbox's 16 MB memory cap
  bounds it. `interpret` then refuses a payload over 16,384 bytes with
  the size reason through `interpret_error`, exactly as the board does.
  (Rejected: `alloc` returning 0 above the limit, which the sandbox
  reports as `NullPointer` with no reason; and a fixed 16,384-byte
  receive buffer, which a larger payload would overrun.) The review goes
  into a static output buffer of 96 KiB: a construct's text is at most
  16/3 of its bytes (a one-byte name `"` minted at −24: 3 bytes,
  `"\" (22)":"-24",` 16 characters; measured, 16,383 bytes of such mint
  give a 77,575-byte review today), so 16,384 bytes give at most 87,382
  bytes plus the review's fixed keys. The implementation derives the
  ratio per construct and tests the worst ones against the buffer.
- **Pi, native preview.** A `String` sink; `conway_preview` parses it
  with `serde_json` as today. Only the `std` feature has this sink.
- **Board.** The firmware prints the review over the debug channel as
  it is written: no buffer at all. A transaction over 16,384 bytes does
  not fit its receive buffer, so the firmware asks the decoder for the
  size refusal (one function, the same text) and prints `REFUSED
  name=<n> the transaction is longer than 16384 bytes`, the Pi's line;
  the comparison's `too-large` expectation becomes `same-as-pi`, still
  with 0 allocations. The signer's display, later work, can write a page
  of the review again whenever the user moves, from the receive buffer,
  without keeping the review.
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
- the slot overflow of issue 70, which goes with `describe`;
- for the firmware, its `[patch.crates-io]` section and the `no_std`
  port of pallas and `serde_json` it exists for
  (`hardware/stm32-measurements/decoder-footprint/port/`), whose only
  other user is the footprint measurement's own firmware (see
  [Decisions needed](#decisions-needed)); the firmware's allocator stays
  only to count, and show, zero allocations.

pallas stays as a dev-dependency of `interpreters/cardano-tx`: today's
`describe`, moved unchanged into the tests, is the oracle of the
differential test and nothing else.

**Tests and inputs whose expectation changes**, each for a listed
reason:

| Test or input | Today | After |
|---|---|---|
| `tests/nesting.rs`, `embedded_cbor_under_any_tag_counts_like_tag_24`, the datum and reference script at 256 levels under tags 0 and 25 | reviewed | refused: tag other than 24 around a datum or script; the cases at 257 levels stay refused for nesting, which runs first |
| `firmware/stm32-decoder/inputs.txt`: `inline-datum-256-tag-25`, `inline-datum-256-tag-0`, `reference-script-256-tag-25` | `at-limit` | `same-as-pi`: both refuse, same reason |
| `inputs.txt`: `over-size-16385` | `too-large` | `same-as-pi`, refused for size on both, 0 allocations on the board |
| `tests/fuel.rs`, the inputs reviewed before the nesting walk | 18 reviewed, the rest refused for depth | the three retagged ones and `over-size-16385` refused for their listed reasons; the test names the class each refusal must have |
| `inputs.txt` and `inputs-heap-ladder.txt`: the inputs of more than 1,488 names in one output (`distinct-` and `colliding-5-byte-names-16384`, `-4-byte-names-16383`, every `most-assets-` rung) | `pi-out-of-fuel`, or shown by the board, or stopping it | `same-as-pi`: refused by both as too big to compact, in constant memory; they stay in the corpus as the inputs that used to exhaust the board. The 1,125-name inputs stay reviewed |

## Testing

Tests come first: each is committed failing, for the reason it states,
before the code that makes it pass.

- **Differential, against today's decoder.** For every input, one of:
  - both review, and the texts are equal byte for byte;
  - the decoder refuses with a reason of a listed class, and a check
    independent of the decoder confirms the class on that input (for a
    duplicate, a plain CBOR walk in the test finds the two equal keys;
    for a non-24 tag, the tag is read at the datum's position);
  - today's decoder refuses, the decoder reviews, and the class is the
    witness set or the auxiliary data: confirmed by replacing the
    witness set with `{}` and the auxiliary data with null, after which
    today's decoder reviews with the decoder's text;
  - today's decoder is wrong, in its one listed case: a validity slot
    whose time overflows 64 bits, where it panics (the tests build in
    debug) or wraps. The test checks the overflow independently and
    expects `slot N`;
  - both refuse.

  Any other outcome fails. Inputs:
  - the four decoder fixtures, the Pi's preprod fixture and both board
    corpora (`firmware/stm32-decoder/inputs`,
    `hardware/stm32-measurements/decoder-footprint/inputs`): 49 inputs;
  - the hand-built cases of the table above and the reviewer's probes
    (asset order, Byron addresses at 119 and 862 bytes, slot overflow,
    empty outputs with a validity slot, the largest mint review);
  - every prefix of each fixture (2,244 inputs), and each byte of each
    fixture replaced in turn by 8 values (17,952): enumerated, not
    random, so a run is the same every time;
  - a mainnet sample: about 50,000 transactions, every transaction of
    randomly drawn blocks (the sampler of the nesting survey, seeds and
    tip recorded), read from the public Koios API. Mainnet is also a
    ground truth: every Conway-era transaction in it was accepted by the
    ledger, so a refusal of one is a decoder too strict (or a listed
    class, such as the Byron bound, proved too strict), and fails the
    run. The transactions are not committed (about 60 MB); their ids and
    SHA-256 are, with the run's tally per class. A committed subset of
    about 200, chosen so that every review field, every certificate kind
    found, both set forms and both output forms occur, runs in CI.
- **Memory bound.** On the host, a counting allocator shows zero
  allocations by the decoder over every input above, and the workspace's
  sizes are constants checked at compile time. On the board, the heap
  ladder up to 5,200 assets (16,382 bytes; now refused as too big to
  compact, which is the point: refused, not stopping), a new ladder of
  valid transactions carrying the most names the ledger allows (outputs
  and mint each at the compact limit, up to 16,384 bytes, built by
  `asset_names_tx`), the 256- and 257-level inputs, the colliding-name
  inputs and the whole firmware corpus: each reviewed identically to the
  Pi or refused with the Pi's reason, none stopping, stack and heap
  stated per input against the formula.
- **Worst cases for time and fuel.** The sorting shapes above, 121 Byron
  outputs of 128 bytes, and 16,384 bytes of mint at −24: board time and
  Pi fuel for each.
- **Review size.** The worst constructions per kind, against the WASM
  buffer.
- **Controls.** Each check is shown to fail: the comparison with one
  byte of a review changed, the allocation test with one allocation
  added, the duplicate check with the sort skipped, the order of assets
  with the review pass's sort skipped.

## Reusable outside this project

- **Check, then write.** A review written only after the whole input
  is checked never shows half of something refused, and needs no
  buffer.
- **Recompute instead of storing.** With the input in memory, any part
  of the review can be written again on demand, sorted parts included; a
  display needs a position, not the review.
- **Memory bound by the input bound.** Where something must be
  remembered per item (here, map keys to find duplicates and to sort),
  a table sized by the largest accepted input is a constant, unlike a
  structure that grows with what the sender chooses to repeat.
- **The pieces have no Cardano knowledge below the grammar**: the CBOR
  reader, the comparator of decoded values, the nesting walk, the bech32
  and base58 writers and the sorted key table are separate modules a
  hardware wallet for another chain could take as they are.
- **A legacy decoder as an oracle, mainnet as ground truth.** The old
  decoder bounds what the new one may show; transactions the network
  accepted bound what it may refuse.
- **Read to the ledger's rules exactly what is signed and shown.** A
  signer that cannot repeat every ledger check (here, Plutus scripts)
  can still state precisely which parts it vouches for.

## Decisions needed

Outside the files this work owns (asked, answered conditionally on this
design's approval):

- `crates/usb-pack`: its two calls to `decode_conway` become the new
  body-range function, and its signed-transaction test reads the witness
  set with pallas directly (a dev-dependency on `pallas-primitives`).
- `hardware/stm32-measurements/decoder-footprint/port/` and the
  footprint measurement's firmware: deleted; the footprint report keeps
  the figures and names the commit to rebuild them from.
- The committed mainnet subset: about 200 transactions, a few hundred
  kilobytes.

## Not verified

- The ledger's rules are read from its source at the versions named,
  not run; the mainnet run is the evidence that no accepted transaction
  is refused, and the differential test that nothing is shown
  differently.
- The 128-byte Byron bound against real Byron outputs: checked by the
  mainnet run.
- The stack constant C, the time, the fuel and the review-size factor
  are estimates until measured.
