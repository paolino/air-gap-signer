# Streaming transaction decoder

**Status: built and measured.** The design below was approved on
2026-12-05 and is what `interpreters/cardano-tx` now is; where the build
taught something the design did not say, the page says so in place. The
figures are measured, with the source named; [Results](#results) gathers
them.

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

## Results

| | Before (pallas and `serde_json`) | Streaming decoder |
|---|---|---|
| Board heap | grows about 160 B per asset; 577,808 B for 3,483 assets; 3,805 stop the firmware | 0, every input |
| Board stack, deepest | 15,496 B | 5,808 B |
| Fixed memory | | workspace 27,652 B (key table 16,384 B, digest table 9,216 B, 256 frames of 8 B) |
| Board time, 16,384-byte size-limit transaction | 110 ms | 39.1 ms |
| Board time, slowest input (4,186 names in an order built against the heapsort) | | 605 ms |
| 1,125 colliding asset names on the board | 1.12 s | 163.5 ms |
| Board code in flash | 319,596 B | 68,280 B |
| Pi fuel, costliest input measured | | 46.7 M (2-byte names with 2-byte length headers); budget 100 M: an argued bound of 81.4 M and 23 % more ([Fuel](#fuel)) |
| Pi fuel, 1,125 distinct names | 10.1 M | 13.4 M (heapsort: no gain from names already in order) |
| Board and Pi | disagreed on many-asset transactions | identical on all 68 board inputs, 0 allocations each (board run 5) |
| Differential test against today's decoder | | 79 corpus inputs, 58 hand-built cases, 2,244 prefixes, 23,509 mutations, 201 committed mainnet transactions; and 31,832 Conway mainnet transactions by hand: all reviewed, 31,824 as today and 8 with issue 70 corrected |

Board figures: [firmware report](stm32-decoder-firmware.md#measurements),
board run 5, image built from commit `8a91739`. Fuel: one `wasm-fuel` run
on the module built from the same commit (`cardano_tx.wasm`, SHA-256
`ae6c524f…`).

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
| Duplicate map keys and set elements | refused, found with a table of item positions sorted in place; structured items compared by digest first; sorted by heapsort | merged as today; a hash set; rescanning for each key; sorting structured items by full comparison; a sort whose worst case depends on the order | merging hides values (measured below); a hash set grows with the count; rescanning costs quadratic time, tens of seconds on the board for 16,384 bytes; full comparisons cost as much as shared prefixes, quadratic for a few items in reverse order |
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

Found by the differential test in the build, each confirmed on its input
by the test's own reader (`interpreters/cardano-tx/tests/differential.rs`):

| Input | Today | Conway ledger | Streaming decoder |
|---|---|---|---|
| an enterprise address with bytes after its 29 | shown, the extra bytes dropped | refused: an address decodes to its end (rigorous decoding from protocol version 7) | refused |
| a pointer address whose fields run past the address, or are wider than 32, 16, 16 bits | shown, re-encoded | refused (`decodePtr`) | refused |
| an inline datum's bytes holding more than one item | shown as the first item, the rest dropped | refused: `bytes .cbor plutus_data` is one item | refused |
| an output's value written `[]` then a coin | shown, the coin taken from outside the array | refused | refused |
| a Byron address not in canonical CBOR, or whose payload is not `[root, attributes, type]` | shown, re-encoded | refused (Byron address decoding) | refused |
| a native script (in a reference script) written as an indefinite-length array | refused: `flat enum requires definite-length array` | accepted (`decodeRecordSum` reads either length) | reviewed; with definite lengths both read it alike |
| 8 of 31,832 Conway mainnet transactions: `valid_until` near 2<sup>64</sup> | wrong dates such as `1970-01-21 00:47:06 UTC` (issue 70) | accepted | `slot N` |

### What the grammar pass checks

To the ledger's decoding rules, refusing where the ledger refuses:

- **The transaction**: `[body, witness set, bool, auxiliary data or
  null]`, nothing after it.
- **The body**: a map with keys 0 to 22 less 6, 10 and 12, none twice;
  every field to the Conway CDDL, including the ones not shown
  (the 17 Conway certificate kinds, 0 to 4 and 7 to 18, the ledger refusing 5 and 6, genesis delegation and moving instantaneous rewards, `Conway/TxCert.hs`; votes, governance proposals with their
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
  network 0 or 1, exactly their length; a pointer address's three
  variable-length integers at most 32, 16 and 16 bits, as the ledger
  decodes them from protocol version 9 (`decodePtr`, `Address.hs`), and
  in shortest form, which the ledger does not require but pallas shows
  (a listed refusal class); or a Byron address,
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
the map or set is walked; when it ends, its items are checked and their
positions dropped. A nested map's positions sit above its parent's.
Every entry in the table stands for at least 2 bytes of input (a map key
and its value; a set element of the sets above is at least a 28-byte
hash), so a 16,384-byte transaction never has 8,192 entries at once.
Witness set elements, which can be a single byte each, never enter the
table. The check depends on what the items are:

- **Flat items**, byte strings of at most 32 bytes (policies, asset
  names, reward accounts, key hashes): the positions are sorted in place
  by a heapsort (`src/sort.rs`) and equal neighbours refused. A
  comparison reads at most 32 bytes and two length headers of any width;
  the heapsort makes at most 2k(1 + ⌊log2 k⌋) comparisons whatever the
  order, 23 per key at the most keys a map may hold (1,488): see
  [Fuel](#fuel).
- **Cost model keys**, integers 0 to 255: found with a bit per key, no
  sort.
- **Structured items**, arrays, maps and tags (inputs, certificates,
  proposals, credentials, voters, action ids): sorting them by full
  comparison costs, per comparison, as much as the items' shared prefix,
  and a few items in reverse order sharing long prefixes made that
  quadratic: 56 million fuel for 20 proposals sharing a 735-integer cost
  model (an input built for the review of this work). Instead each item
  is read once into a 128-bit BLAKE2b digest of its decoded value (a
  token per integer, string, array or map start and end, and tag,
  whatever the encoding), into a digest table of 512 entries (a
  structured item is at least 32 bytes, so a set holds no more). The
  digests are sorted, and only items of equal digest are compared in
  full. The work is linear in the set's bytes, plus k log k comparisons
  of 16 bytes, whatever the items' order or shared prefixes; that input
  now costs 10.8 million.

**Agreement with the ledger's equality.** The digest is a function of
the decoded value the comparator sees, so items the comparator finds
equal have equal digests and are compared in full, and the comparator
decides, as before. Items of different digest are different values. Two
different values with equal digest, a BLAKE2b collision, are compared in
full and found different: a collision costs one full comparison, never a
wrong answer. So the equality is exactly the comparator's, with the
limits stated above.

**Finer than the ledger, where it is safe.** The comparator, and so the
digest, compares a nested map's entries and a nested set's elements in
the order they are written, and keeps a nested set's optional tag 258;
the ledger decodes those into maps and sets, equal whatever the order or
the tag. So two proposals whose parameter updates, cost models or
treasury withdrawals list the same entries in another order, or two
pool registrations whose owners, or two committee updates whose members
to remove, are the same set written in another order or with and without
tag 258, are different here and duplicates for the ledger. The decoder
reviews such a transaction and the ledger refuses it; its body is shown
as it is read, so this falls under rule 3. (Inputs built for the design
review show each case.)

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

Sizes for a 32-bit target; the workspace's are checked at compile time
(`stream.rs`: a frame is 8 bytes, the workspace at most the key table,
the digest table, the frames and a counter).

| Part | Size | Bound by |
|---|---:|---|
| nesting walk frames | 256 × 12 = 3,072 B, stack | depth (issue 59, unchanged) |
| walk frames for Plutus data, native scripts, digests, the witness set and auxiliary data | 256 × 8 = 2,048 B, workspace | depth: the only recursive parts, walked with an explicit stack |
| key table | 8,192 × 2 = 16,384 B, workspace | input size: every entry stands for at least 2 bytes |
| digest table | 512 × 18 = 9,216 B, workspace | input size: a structured item is at least 32 bytes |
| body field table, network, body range | about 100 B, in `Checked` | fixed |
| one digest's state and token buffer | about 350 B, stack | fixed |
| base58 of one Byron address | 144 B of limbs and 180 B of digits, stack | the 128-byte Byron bound |
| decoder heap | 0 | no allocator is used |

**Memory: workspace 27,652 B, fixed; stack at most 5,808 B measured; heap
0.** Board run 5: 3,888 B for a refusal for depth, 5,356 to 5,808 B for
reviews. Nothing grows with assets, outputs, certificates or any other
count.

**Time.** The size and nesting passes are linear in the input; the
grammar pass is linear plus, per checked map or set of k entries, at most
2k(1 + ⌊log2 k⌋) + k − 1 comparisons (heapsort and the duplicate scan) of
at most 32 bytes (flat items) or of 16-byte digests (structured items);
the review pass is linear plus the same sorts for each output's assets,
the mint and the withdrawals. Measured on the board at 64 MHz (board run
5): the 16,384-byte size-limit transaction 39.1 ms; 4,029 names at the
compact limit 582 ms; the costliest review found, 1,488 minted names and
1,801 held, 478 ms; 120 Byron addresses of 128 bytes 499 ms; the slowest,
4,186 names in an order built against the heapsort, 605 ms.

## Fuel

The Pi's sandbox counts every WebAssembly instruction against one budget
per call (`FUEL_LIMIT`, `crates/signer-core/src/wasm_sandbox.rs`; issue
67). It must be enough for every transaction of at most 16,384 bytes, or
the Pi refuses what the board shows. **The budget is an argued bound on
the decoder's work, plus a margin; the costliest inputs found are checks
on the argument.**

**Measured on** the module built from commit `8a91739` (`cardano_tx.wasm`,
SHA-256 `ae6c524f3157a322…`), and a measurement build of the same source
with the `measure-sort` feature, whose sorting and duplicate scan do
nothing (SHA-256 `b2e2321c96f00a88…`). Comparisons are counted by the
`count-sort` feature's `sort-count` example on the host; the algorithm is
deterministic, so the WASM module makes the same ones. Inputs: every
committed corpus input (the fixtures, the board inputs, among them 24
built by the design reviewer to exhaust the fuel, and the footprint
inputs), the committed mainnet subset, the metadata of empty lists of
issue 67, and twelve sorting shapes (`tests/sort_shapes.rs`): 293 inputs,
257 reviewed, 36 refused, none out of fuel. For each input, the check pass
is split from the review pass without instrumenting the module: the same
input with one byte appended is refused only after the whole check.

**The bound: fuel ≤ L·n + W·r + T, with n ≤ 16,384 input bytes and r ≤
98,304 review bytes (`REVIEW_MAX`).**

1. **Work linear in the input, L = 884.7 per input byte.** Checking
   without sorting costs at most 759.3 per byte, on 5,407 pool relays
   `[2, ""]` in one certificate (`fuel-attack-a11-…`): items of one to
   three bytes, each read through the variant and tuple readers, checked,
   and tokenised for its certificate's digest; no shape tried costs more
   per byte. On that input the review pass's skips over the unshown
   certificate add 125.4 per byte, the most of any input whose review is
   short. 884.7 × 16,384 = 14.5 million.
2. **Work linear in the review, W = 159.8 per review byte.** The review
   pass without sorting and without its skips is at most 159.8 per
   review byte, on 2-byte asset names with 9-byte length headers
   (`shape-h9-l2`): each short name's header read, its text escaped and
   written in hex. 159.8 × 98,304 = 15.7 million. (Base58, the only
   writer quadratic in its item, costs 146.3 per byte on 120 Byron
   addresses of 128 bytes.)
3. **Sorting, T = 2 × 1,562.6 per input byte.** Keys are sorted by an
   in-place heapsort (`src/sort.rs`), which makes at most
   2k(1 + ⌊log2 k⌋) comparisons for k keys whatever their order (a test
   checks the count on sorted, reversed, V-shaped, organ-pipe, equal,
   sawtooth and random orders up to 4,096 keys), and the duplicate scan
   k − 1 more. No checked map or set has more than 1,488 keys (the
   compact limit bounds a policy's names while they are read; the other
   maps' keys are 28 bytes or more), so at most 23 comparisons per key.
   A comparison costs at most c(h, L) for keys of L bytes written with an
   h-byte length header, so sorting costs at most 23 c(h, L) / (h + L + 1)
   per input byte the keys occupy (a key, its header and at least one
   byte of value). Measured for every width on the sorting shapes, names
   in random order sharing all but their last two bytes:

   | h, L | c per comparison | 23 c / (h + L + 1) |
   |---|---:|---:|
   | 1, 1 | 190.0 | 1,456.4 |
   | 1, 2 | 200.3 | 1,152.0 |
   | **2, 2** | **339.7** | **1,562.6** |
   | 3, 2 | 373.3 | 1,431.1 |
   | 9, 2 | 465.3 | 891.9 |
   | 1, 16 | 524.1 | 669.7 |
   | 2, 32 | 1,036.1 | 680.9 |
   | 9, 32 | 1,163.0 | 636.9 |

   The maximum is short names with a 2-byte header. Structured items
   (inputs, certificates, proposals) are sorted by 16-byte digest at about
   180 per comparison and are at least 32 bytes each, about 130 per
   byte. Cost model keys are not sorted: their duplicates are found with
   a bit per key (keys 0 to 255). Two passes sort, the check (every
   checked map and set) and the review (assets, mint, withdrawals): both
   are counted. 2 × 1,562.6 × 16,384 = 51.2 million.

With the per-call overhead (4,339 on the smallest input), **the bound is
81.4 million. `FUEL_LIMIT` is 100,000,000: the bound and 23 % more**, for
costs per byte above the largest measured. The constants are the largest
measured over the shapes tried; the argument is that each is reached on
the shape that maximises its term, not that no other shape could exceed
it, hence the margin. The bound is well above every input measured: the
costliest, `shape-h2-l2`, needs 46.7 million (4 ms on the development
host); 81.4 million would take about 7 ms. The Pi was not measured.

| Input | Bytes | Before (issue 67, or the old module on the reviewer's inputs) | Now |
|---|---:|---:|---:|
| `0a0f9d4c3b15` | 1,492 | 425,418 | 187,419 |
| `distinct-5-byte-names-7998` (1,125 names) | 7,998 | 10,080,251 | 13,384,397 |
| `size-limit-16384` | 16,384 | | 2,770,124 |
| metadata of empty lists | 14,000 | 13,475,368 | 6,336,421 |
| `compact-limit-16383` (4,029 names) | 16,383 | | 37,956,024 |
| `fuel-attack-bomb-k20-m735-rev` (20 proposals) | 16,369 | 3,628,842 | 10,759,085 |
| `fuel-attack-f1-shuffled-2byte-escaped-4106-names` | 16,383 | 30,005,172 | 38,428,069 |
| `fuel-attack-canon2-all1-vshape-rev-n4186` | 16,383 | | 37,686,209 |
| `fuel-attack-b3-all1-f65-vshape-n2505` (4-byte headers) | 16,383 | | 32,990,087 |
| `fuel-attack-a11-cert-relays-k5407-tiny-review` | 16,383 | | 14,494,203 |
| `shape-h1-l1` | 16,384 | | 34,864,113 |
| `shape-h2-l2` (costliest measured) | 16,382 | | 46,689,421 |

The heapsort trades the old sort's speed on keys already in order for a
known worst case: inputs whose names come in order, like
`compact-limit-16383` and the 1,125-name inputs, cost more than before
(38.0 million against 10.0 million), and no order costs more than the
bound. Tests hold the budget (`tests/sandbox.rs`): the Pi path gives the
host's answer on each of the 24 inputs built to exhaust it and on the
sorting shapes. At the head reviewed before this repair,
`fuel-attack-b3-all1-f65-vshape-n2505` ran out of fuel.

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

Tests came first: `e54736b` committed them failing, against a stub of the
interface that refused everything, before the decoder (`ee720d9`).

- **Differential, against today's decoder** (`tests/differential.rs`,
  today's `describe` moved unchanged into `tests/oracle`). For every
  input, one of:
  - both review, and the texts are equal byte for byte;
  - the decoder refuses with a reason of a listed class, and the test's
    own CBOR reader (`tests/tree`) confirms the class at the byte the
    refusal names: an earlier equal key or element, a key the grammar does
    not list, an address of the wrong length, network or type, a pointer
    field too wide, a Byron address re-encoded or with a wrong checksum,
    a tag other than 24, embedded CBOR of more than one item, an output
    array of the wrong shape, a quantity of 0, a policy without names, a
    multi-asset too big to compact, certificate kinds 5 and 6, bytes after
    the transaction;
  - today's decoder refuses, the decoder reviews, and either the
    difference is in the witness set or the auxiliary data (with those
    replaced by `{}` and null, today's decoder reviews it with the
    decoder's text), or it is an indefinite length pallas does not read
    (written with definite lengths, both review it with the same text);
  - today's decoder is wrong on a validity slot whose time overflows 64
    bits (issue 70): it panics in a debug build or shows a wrapped date in
    a release build; the test checks the overflow on the input and expects
    `slot N`;
  - both refuse.

  Any other outcome fails, and the failures are listed. Inputs and
  outcomes:

  | Inputs | Count | Outcome |
  |---|---:|---|
  | decoder fixtures, the Pi's preprod fixture, both board corpora (with the 24 inputs built for the design review to exhaust the fuel) | 79 | all pass |
  | hand-built: the table above, the design reviewers' probes, the 17 certificate kinds, the 7 governance actions, one transaction with every body field | 58 | all pass |
  | every prefix of each fixture | 2,244 | both refuse |
  | each byte of each fixture replaced by 8 values | 23,509 | 19,656 reviewed alike; the rest refused by both, or by the decoder for a confirmed class |
  | committed mainnet subset (`tests/mainnet`, chosen by `tools/mainnet_subset.py`) | 201 | all reviewed alike |
  | mainnet sample, by hand (`MAINNET_SAMPLE`, `the_whole_mainnet_sample`) | 31,832 | all reviewed: 31,824 alike, 8 with issue 70 corrected |

  The mainnet sample is every transaction of 3,200 blocks drawn at random
  from the first Conway block (10,781,331) to the tip (14,289,883), and
  the 300 most recent, read from Koios on 2026-12-05
  (`tools/mainnet_sample.py`, seed 64; `tests/mainnet-sample.json` records
  the tip, the counts and the SHA-256 of the manifest). It is 31,832
  transactions, not the 50,000 the design expected: Conway blocks hold
  fewer transactions than the nesting survey's mix of eras. Every one was
  accepted by the ledger, and none is refused. The subset covers every
  body field, certificate kind, set and output form that occurs in the
  sample; the sample has no governance proposal, treasury value,
  donation, pointer address or certificate of kinds 14 to 17, which only
  the hand-built cases cover.
- **Memory** (`tests/memory.rs`). A counting allocator: 0 allocations
  checking and writing every corpus input and hand-built case; the
  fixtures, the compact-limit transactions and every certificate kind and
  governance action are among those reviewed. The workspace's sizes are
  checked at compile time. On the board, every input reports 0
  allocations (`compare-with-pi.sh` fails otherwise).
- **Review size and fuel** (`tests/review.rs`, `tests/sandbox.rs`). The
  fullest valid review per byte, 16,383 bytes giving 70,580, fits the
  96 KiB WASM buffer; a sink a tenth that size reports `Full`. The Pi's
  sandbox reviews that transaction within its fuel, and gives the host's
  answer on each of the 24 inputs built to exhaust it and on the sorting
  shapes; a test checks the heapsort's comparison bound on adversarial
  orders.
- **Controls**, each made by breaking the subject on purpose and
  restoring it (output kept with the work): the review pass without its
  sort fails the order test; the duplicate check skipped fails the
  hand-built cases; one allocation in `check` fails the memory test; `ADA`
  written `ADa` fails 14 of the 49 corpus inputs; the workspace's
  compile-time check fails with a wrong frame size; the board comparison
  fails on a changed review byte, an allocation, and a missing result.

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

## Decisions taken

Outside the files this work first owned, approved with the design:

- `crates/usb-pack` takes the body range from `cardano_tx::body_range`,
  and its signed-transaction test reads the witness set with pallas
  directly (a dev-dependency on `pallas-primitives`).
- `hardware/stm32-measurements/decoder-footprint/port/` and the footprint
  measurement's firmware and scripts are deleted; the footprint report
  keeps the figures and names the commit to rebuild them from.
- The committed mainnet subset: 201 transactions, 828 KB.
- `FUEL_LIMIT` in `crates/signer-core` raised to 100,000,000 (see
  [Fuel](#fuel)).

## Not verified

- **The ledger's rules are read, not run.** They come from its source at
  the versions named; the mainnet run is the evidence that no accepted
  transaction is refused, the differential test that nothing is shown
  differently from today's decoder, which is not the ledger.
- **Parts only hand-built transactions reach.** Governance proposals,
  treasury value, donation, pointer addresses and certificates of kinds
  14 to 17 occur in no mainnet transaction of the sample.
- **The constants of the fuel bound** are the largest measured over the
  shapes tried, each on the shape argued to maximise its term, not proven
  largest; the margin of 23 % is for costlier shapes. The board has no
  fuel; its time for the slowest input tried is 605 ms.
- **Equality coarser than the decoder's.** Proposals whose maps list the
  same entries in another order, or fractions written differently, are
  not found as duplicates; the ledger refuses such a transaction, and its
  body is shown as read (rule 3).
- **The witness set and auxiliary data** are read for shape only; the
  ledger's checks there, Plutus scripts deserialised among them, are not
  repeated.
- **The Pi.** The Raspberry Pi is not attached: the "Pi" is the WASM
  module in `signer-core`'s sandbox on the development host. Fuel counts
  are the Pi's on any host; times are not.
- **The board's display.** The firmware prints the review; browsing it on
  a display by writing a page again on demand is designed, not built.
