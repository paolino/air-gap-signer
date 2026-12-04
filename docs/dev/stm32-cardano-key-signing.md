# Cardano key signing on the STM32H573

This page measures signing with a Cardano wallet key on the STM32H573 controller, as a reference for
[issue 56](https://github.com/paolino/air-gap-signer/issues/56). It records where the key sits at each step and what the SE051 can still enforce. It provides evidence for
issues [10](https://github.com/paolino/air-gap-signer/issues/10),
[11](https://github.com/paolino/air-gap-signer/issues/11),
[12](https://github.com/paolino/air-gap-signer/issues/12),
[38](https://github.com/paolino/air-gap-signer/issues/38) and
[39](https://github.com/paolino/air-gap-signer/issues/39). It does not settle any of them.

## Result

The STM32H573I-DK board turns a public test recovery phrase into a signed Cardano witness. The steps are the CIP-3 master key, derivation along a CIP-1852 path, and signing with the 64-byte extended key. All 22 known-answer lines equal the output of `cardano-address` 4.1.0 and `cardano-cli` 11.7.0.0.

The 22 lines cover master keys, child keys, public keys, addresses and the signature. In software, phrase to signature takes 1.36 s. PBKDF2 accounts for 1.34 s of that. On the chip's hash unit, PBKDF2 drops to 0.19 s. A signature takes 5.6 ms. The whole path adds 132 KB of flash and needs at most 2.7 KB of stack.

Derivation, public key computation and signing show no timing that depends on the secret key. Phrase decoding does branch on the words.

The cost is custody. The key is in plain form in controller RAM whenever it is used. Copies stay on the stack after each step until something overwrites them. The SE051 can no longer guard each signature. It can guard only the release of a wrapped key, through its PIN retry limit and a phone-authenticated session.

## Where the key is at each step

```mermaid
flowchart LR
    subgraph rest[At rest: one of]
        A1[SE051 data object or SE051-held wrapping key<br/>release gated by PIN retry limit and session]
        A2[Controller flash wrapped by SAES with DHUK<br/>or Secure Manager trusted storage]
    end
    P[Recovery phrase<br/>words in controller RAM] --> M[Master key 96 bytes<br/>PBKDF2 state, controller RAM<br/>1.34 s software, 0.19 s hash unit]
    M --> C[Account and address keys<br/>controller RAM, 2 ms plus 3.4 ms per soft step]
    rest -. unwrap into .-> C
    C --> S[Signature<br/>scalar and nonce prefix in controller RAM, 5.6 ms]
    S --> W[Witness: public key and signature<br/>leave over USB]
```

| Step | Memory holding the key | For how long | Who could read it | What the SE051 can still enforce |
|---|---|---|---|---|
| Stored at rest | One of: an SE051 object (or an SE051-held key wrapping a flash copy); controller flash wrapped by SAES with the derived hardware unique key; Secure Manager internal trusted storage. Plain controller flash is a fourth option. Until a product state above Open is set, any debugger can read it. | Until deleted | SE051 object: only through a session that meets its policy. SAES-wrapped: only code running in the same TrustZone state and boot isolation level on the same chip (RM0481 §3.9.1). Trusted storage: the Secure Manager and its callers (UM3254 §4.1.3). | PIN retry limit and session authentication on the release of the key or of its wrapping key. Release can need a phone-authenticated session if the object policy names one. |
| Master key derivation | Controller SRAM (stack, SRAM1 in this firmware): entropy, PBKDF2 blocks, the 96-byte master key. With the hash unit, also the HASH data and context registers. | 1.34 s in software, 0.19 s on the hash unit. After return, one copy of the entropy and of each master key part stays on the stack until overwritten (measured). | Any code in the same security domain, DMA it sets up, and the debugger in product states Open, Provisioning and TZ-Closed (non-secure code). In Closed and Locked, only after debug authentication or never (RM0481 §3.11.2, UM3254 §6.3). Tamper erase does not cover SRAM1 or SRAM3 (RM0481 §3.8.3). | Nothing: the chip is not involved. |
| Child derivation | Controller SRAM: parent and child extended keys, HMAC state. | 2.0 ms for the three hardened account steps, then 3.4 ms per soft step. One copy of each child key part stays on the stack after return (measured). | As above | Nothing, unless the account key itself was released by the SE051. Then the release is what it guarded. |
| Signing | Controller SRAM: scalar `kL`, nonce prefix `kR`, the scalar in reduced form inside `ed25519-dalek` | 5.6 ms. No byte-form copy of `kL`, `kR`, the chain code or the reduced scalar was found on the stack after return (a lower bound, see method). | As above | Nothing per signature. Once released, the controller can sign any number of digests until it wipes the key. |

For plain Ed25519 keys created from a 32-byte seed, the SE051 still signs internally. There, the chip refused a signature before authentication and with a changed PIN sequence ([prototype rig](prototype-rig.md#chip-enforced-joystick-pin-bench-test), pull request 41). Lockout was not exercised. This page changes nothing for those keys.

One observation narrows why the SE051 cannot take a Cardano key. Signing with the clamped scalar, as RFC 8032 does, gave the same signatures as the Cardano rule on every vector here (see the controls). A CIP-3 root scalar already has the clamped bit pattern. Each derivation step adds less than 2^227, which keeps that pattern along CIP-1852 paths. So the signing arithmetic is compatible. The obstacle is that the SE051 accepts only a 32-byte seed and derives the scalar and nonce prefix itself by SHA-512. No seed is known for a derived key. That the SE051 accepts only seeds comes from reading NXP middleware source, not from running the chip.

## Vectors and their sources

| Input | Source |
|---|---|
| `eight country switch draw meat scout mystery blade tip drift useless good keep usage title`, no passphrase and passphrase `foo`, with both master keys | [CIP-3 Icarus, test vectors](https://github.com/cardano-foundation/CIPs/blob/a36e1ebca139ab4b31e12f0bf84bfb99481528bb/CIP-0003/Icarus.md#test-vectors) |
| `test walk nut penalty hip pave soap entry language right filter choice` with root, account 0 and 1, and address keys `0/0`, `0/1`, `0/1442` | cardano-addresses [golden test vector](https://github.com/IntersectMBO/cardano-addresses/blob/82ead7175fc49173c92e1738969f447753fb9693/test/golden/addresses_test_walk_nut_penalty_hip_pave_soap_entry_language_right_filter_choice/actual) |
| Payment key `addr_vk1w0l2…80zhd` and its type-6 testnet address | [CIP-19 test vectors](https://github.com/cardano-foundation/CIPs/blob/86b89208d3b2aabb5dcc5b778dfbe09096b4e114/CIP-0019/README.md#test-vectors): the same key as address key `0/0` of the phrase above |
| `art forum devote street sure rather head chuckle guard poverty release quote oak craft enemy` (timing of phrase decoding only) | cardano-addresses golden test directory of that name |
| Message signed: transaction id `4f4029…5c9c` of a never-submitted testnet body paying the `0/0` enterprise address from a made-up input | Built by `cardano-cli conway transaction build-raw` in [`known-answer/expected.sh`](https://github.com/paolino/air-gap-signer/blob/feat/stm32-cardano-key-signing/hardware/stm32-measurements/cardano-keys/known-answer/expected.sh) |

No real wallet was generated or stored.

## Known-answer comparison

`known-answer/expected.sh` produces every expected line with independent tools only. `cardano-address key from-recovery-phrase`, `key child`, `key public --with-chain-code`, `address payment` and `address delegation` give the keys and addresses. `cardano-cli key convert-cardano-address-key` and `transaction witness` give the signature. `known-answer/compare.sh` then requires each of the 22 names to appear exactly once, with the expected value.

| Lines | Count | Board | Host |
|---|---:|---|---|
| CIP-3 master keys (hex), without and with passphrase | 2 | equal | equal |
| `root_xsk`, `acct_xsk` 0 and 1, `acct_xvk` 0, `stake_xvk` `2/0` | 5 | equal | equal |
| `addr_xsk`, `addr_xvk` for `0/0`, `0/1`, `0/1442` | 6 | equal | equal |
| Enterprise and base testnet addresses for the same three keys | 6 | equal | equal |
| Witness public key, signature, and the signature verifying | 3 | equal | equal |

Evidence: [`results/board-run.log`](https://github.com/paolino/air-gap-signer/blob/feat/stm32-cardano-key-signing/hardware/stm32-measurements/cardano-keys/results/board-run.log) and [`results/expected.txt`](https://github.com/paolino/air-gap-signer/blob/feat/stm32-cardano-key-signing/hardware/stm32-measurements/cardano-keys/results/expected.txt).

The comparison can fail, and did in each of these controls ([`results/controls.txt`](https://github.com/paolino/air-gap-signer/blob/feat/stm32-cardano-key-signing/hardware/stm32-measurements/cardano-keys/results/controls.txt)):

- One digit of the signature changed: red.
- A line removed: red.
- One character changed in the board log: red.
- A build hashing the child index big-endian: red, with 36 lines differing.

A build signing with the clamped scalar stayed green, for the reason given above.

The core crate's unit tests assert the published values and the `cardano-cli` signature. They pass unchanged. Each test failed under at least one deliberate change: index byte order, nonce prefix taken from the chain code, or 2048 PBKDF2 rounds.

## Cost on the board

**Method.** The firmware runs on the STM32H573I-DK. The clock is 250 MHz from the internal 64 MHz oscillator through PLL1 (divide by 16, multiply by 125, divide by 2), with voltage scale 0. Flash latency is 5 and the instruction cache is on, all read back from the RCC, FLASH and ICACHE registers.

Every number is the Cortex-M33 cycle counter (DWT) read around one call, with interrupts unused. Times are cycles divided by 250 MHz. The host time-stamped two board messages 2.5 × 10⁹ cycles apart: they came 10.011 s apart, so the real clock is 249.7 MHz and real times are 0.11% longer. That stays within the internal oscillator's tolerance; the board crystal was not used.

The figures are from the last run, [`results/board-run.log`](https://github.com/paolino/air-gap-signer/blob/feat/stm32-cardano-key-signing/hardware/stm32-measurements/cardano-keys/results/board-run.log). Across five runs of builds whose code layout differed, the same operation moved by at most 0.4%. Runs 4 and 5, whose images differ only in nine bytes of panic-location data, agreed to within 8 cycles on every timed operation.

| Operation | Cycles | Time |
|---|---:|---:|
| Recovery phrase to entropy, 12 words | 36,605 | 0.15 ms |
| CIP-3 master key, PBKDF2-HMAC-SHA512 4096 rounds, software | 335,685,310 | 1,342.7 ms |
| CIP-3 master key on the hash unit (same result) | 47,092,481 | 188.4 ms |
| Account key `1852'/1815'/0'` (three hardened steps) | 498,386 | 2.0 ms |
| One hardened step | 165,537 | 0.66 ms |
| One soft step (includes the parent public key) | 838,234 | 3.35 ms |
| Public key | 673,098 | 2.69 ms |
| Signature of a 32-byte transaction id (includes the public key again) | 1,397,379 | 5.59 ms |
| Signature verification | 1,904,406 | 7.62 ms |
| Phrase to signature, whole path in software | 339,295,469 | 1,357.2 ms |

A full CIP-1852 address key from the master key (three hardened and two soft steps) takes 8.7 ms. If the signer keeps the address key, or a wrapped account key, the per-transaction cost is a single signature: 5.6 ms. PBKDF2 is paid only when the phrase is used.

**Flash and RAM.** The flash figure is the sum of the vector table, code, read-only data and initial data sections, read from each image with GNU `size` ([`board/sizes.sh`](https://github.com/paolino/air-gap-signer/blob/feat/stm32-cardano-key-signing/hardware/stm32-measurements/cardano-keys/board/sizes.sh)). The three small images share the clock setup and RTT output and differ only in the Cardano code. Release profile, `opt-level = 3`, with `curve25519-dalek` precomputed base-point tables.

| Image | Flash bytes | Above baseline | Static RAM bytes |
|---|---:|---:|---:|
| Baseline: clock, cache, RTT, exit | 10,736 | | 4,168 |
| Sign with a stored extended key | 95,092 | 84,356 | 4,168 |
| Phrase, master key, derivation, signature | 142,984 | 132,248 | 4,168 |
| Measurement firmware | 213,940 | | 4,504 |

The Cardano code adds no static RAM; 4,096 of the 4,168 bytes are the RTT buffer. Stack was measured on the board. The stack area is filled with a pattern, one phase runs, and the deepest overwritten word is found.

| Phase | Deepest stack | Above the idle 328 bytes |
|---|---:|---:|
| Master key, software | 2,272 | 1,944 |
| Two soft derivation steps | 2,516 | 2,188 |
| Signature | 2,988 | 2,660 |

## Secret-dependent timing

**How it was checked.** Two methods were used.

First, a timing test on the board. Eight distinct secret keys (hardened children 0 to 7 of account 0) each went through every operation. The firmware ran one discarded warm-up pass, then one pass in key order and one in reverse order, and printed both rows in key order. A cost that follows the key shows in the same column of both rows. One that follows the position in the pass does not.

The same harness timed `curve25519-dalek`'s variable-time double scalar multiplication on the same keys, as a control that must show key-dependent time.

Second, reading the source. `curve25519-dalek` 4.1.3 selects table entries by scanning every entry with constant-time conditional assignment (`LookupTable::select` in `window.rs`). The derivation's additions are fixed-length byte loops over public indexes. SHA-512 is the `sha2` software implementation, which has no table indexed by data. Source reading is a lead, not evidence. The timing test is the evidence, and it covers only timing on this core.

| Operation | Spread across 8 keys, both passes (cycles) | Follows the key? |
|---|---:|---|
| Hardened derivation step | 0 | no variation |
| Soft derivation step | 53 | no: in this run key 7 is +2 in one pass and +53 in the other. In earlier runs of the same series the outlier fell on key 3 (run 3) or key 4 (run 4), and run 5 had none. |
| Public key | 0 | no variation |
| Signature | 2 | no: a single outlier in one pass |
| Control: variable-time double scalar multiplication | 21,992 | yes: each key's value repeats in both passes within 4 cycles |
| Master key over 4 entropies | 10 (out of 335.7 million) | no consistent column |
| Phrase decoding, two public 15-word phrases | 848 | not resolved: one phrase repeats within 14 cycles, the other moves by 848 between passes |

Derivation, public key and signature show no key-dependent timing at single-cycle resolution. The control varies by 22 thousand cycles with the key, so the test detects key-dependent time when it is there.

Phrase decoding does branch on the secret words. `bip39` 2.2.2 finds each word by binary search over the sorted word list (`Language::find_word`). Each string comparison stops at the first differing byte. The board run could not separate phrase from position, so the size of the leak is not measured. Decoding happens only when the phrase is entered or restored.

The private-key Bech32 strings in the known-answer section are printed for the comparison only. Their encoder branches on the data, and a signer would never print them.

## Hardware features

| Feature | Usable for | Measured or documented | Available to an application under Secure Manager |
|---|---|---|---|
| HASH unit, SHA-512 and HMAC | PBKDF2 for the master key; the HMAC in each derivation step | Measured: one 128-byte SHA-512 takes 3,324 cycles against 39,584 in software, and one HMAC iteration 5,940 against 40,940. PBKDF2 on the hash unit gives the same master keys for all three vectors in 188 ms against 1,343 ms. ST documents 98 cycles per 1024-bit SHA-512 block plus driver overhead (RM0481 §40.2). | Only through the PSA Crypto API, which lists HMAC-SHA2-512 (UM3254 table 2, table 20). The cost of that call path was not measured. |
| PKA public key accelerator | Not Ed25519. "Binary curves, Edwards curves and Curve25519 are not supported by the PKA" (RM0481 §3.10.1 and §41.4.4). | Documented | PSA Crypto API only, ECDSA and ECDH curves, no EdDSA (UM3254 table 2) |
| True random number generator (NIST SP 800-90B entropy source) | Generating a new recovery phrase. Ed25519 signing is deterministic and does not need it. | Documented (RM0481 §36) | PSA Crypto API only |
| SAES with the derived hardware unique key (DHUK), wrapped-key mode | Keeping a stored Cardano key encrypted at rest. Only the same chip, in the same TrustZone state and boot isolation level, can unwrap it (RM0481 §3.9.1, §38.2). | Documented, not exercised | PSA Crypto API only. The Secure Manager's trusted storage encrypts with a unique 256-bit key (UM3254 §4.1.3). |
| Product state Closed or Locked | Closing the debug port, which in the states below them can read controller RAM holding the key | Documented (RM0481 §3.11.2, table 23). No option byte or state was changed. Debug access and flash writes worked on the board throughout, as they do in state Open. | Production uses Closed or Locked (UM3254 §10.10.2.2). The Secure Manager sets at least TZ-Closed, in which a debugger still reaches non-secure code (UM3254 §6.3, §13). |
| Tamper pins and internal tamper | Erasing secrets on attack: backup registers, SRAM2, instruction cache, and keys in SAES, AES, HASH and PKA. SRAM1 and SRAM3 are not in that list (RM0481 §3.8.3). | Documented | External tampers cannot be enabled under the Secure Manager. It enables internal tampers 9 and 15, and it erases its own SRAM and the backup registers (UM3254 §6.6). |

What the production lifecycle switches on, per UM3254:

- The Secure Manager reserves HASH, SAES, AES, PKA, RNG and the instruction cache. A non-secure application reaches the crypto units only through its API (table 20).
- That API has no EdDSA (table 2). A Cardano key therefore has to be used by application code, as measured here, or inside a secure module. Secure modules need ST's separately licensed development kit (§1.3.5, §2.2), and that route was not evaluated.
- Debug is closed in Closed and Locked.
- External tamper pins stay off.

Sources: RM0481 Rev 6 (November 2026), UM3254 Rev 9 (November 2026), datasheet DS14121 Rev 5, UM3143 Rev 2 (Discovery kit).

## Copies left on the stack

**Method.** The firmware keeps reference copies of each secret in a static area outside the stack. For each phase it does the following:

1. Fill the unused stack with a pattern.
2. Count every byte-exact copy of each secret in the stack area. This "before" count was 0 in all 19 cases.
3. Run the phase.
4. Count again.

The scanner reads the reference one byte at a time, so it makes no copy itself.

As a control, a deliberate copy in a live frame is found (1). After that frame returns, the scanner's own frame overwrites it (0). The counts below are therefore lower bounds. The scan also does not look for the scalar in the limb form `curve25519-dalek` computes with.

| After | Secret | Copies on the stack |
|---|---|---:|
| Master key, software | entropy | 1 |
| | master `kL`, `kR`, chain code | 1, 1, 1 |
| Master key, hash unit | entropy | 0 |
| | master `kL`, `kR`, chain code | 1, 1, 2 |
| Address key `0/0` from account 0 | account `kL`, `kR`, chain code | 0, 0, 0 |
| | address key `kL`, `kR`, chain code | 1, 1, 1 |
| Signature | address key `kL`, `kR`, chain code, reduced scalar | 0, 0, 0, 0 |
| Filling the stack again | all of the above | 0 |

The extended key type wipes itself when dropped, but moves, return values and intermediate buffers leave copies behind. A signer that holds Cardano keys would wipe the used stack region after each step and keep these buffers in SRAM2, which tamper erase covers. That design choice is not measured here.

## Sentences that claim keys never leave the secure element

None of these files was edited. For a Cardano key derived as above, each statement no longer holds.

| File and line | Sentence |
|---|---|
| `README.md:17` | "Transactions arrive on a USB stick, get displayed for human review, and are signed by a hardware secure element (SE050) that never exposes private keys." |
| `README.md:42` | "**Secure element** — private keys live in an SE050 chip." |
| `docs/index.md:5` | "The device never touches a network. Transactions arrive on a USB stick, get displayed for human review, and are signed with keys held in a secure element that never exposes them." |
| `docs/index.md:31-32` | "**Secure element** — private keys live in an NXP SE050 chip connected via I2C. The Pi never sees raw key material." |
| `docs/architecture/secure-element.md:9-10` | "A hardware secure element solves this: the chip holds the private key internally and enforces PIN retry limits (e.g. lockout after 10 failures)." |
| `docs/architecture/secure-element.md:12-13` | "During provisioning the seed is exported once to a private USB stick for offline backup — after that the key lives only inside the chip." |
| `docs/architecture/secure-element.md:21` | "Hardware key generation and signing — private key never leaves the chip" |
| `docs/architecture/secure-element.md:29-30` | "The SE050 (~5-10 EUR) signs natively with these curves — the private key never reaches the Pi." |
| `docs/architecture/secure-element.md:122` | Threat-table row "Side-channel on Pi": "Pi never handles raw key material — SE050 signs internally" |
| `docs/architecture/signing-spec.md:17` | "The device sends the hash to the secure element, which signs internally and returns the signature. The private key never leaves the chip." |
| `docs/architecture/comparison.md:9` | "Private key never leaves the secure element" |
| `docs/architecture/comparison.md:86-88` | "**Software Ed25519 on the Shell MCU**. The STM32H573 has enough power, but the private key would leave the secure element, breaking the core security property." (This describes the Cardano case measured here.) |
| `docs/architecture/comparison.md:90-92` | "Air-Gap-Signer uses the NXP SE050, which supports Ed25519 natively in hardware (the chip signs internally — the private key never reaches the host CPU)." |
| `docs/dev/phases.md:33` | "Key generation inside SE (private key never exported)" |
| `hardware/front-board/secure-project.md:12` | "A soldered SE051C2 holds the wallet signing keys." |

These sentences assume the chip signs with wallet keys, and would need the same exception:

- `hardware/front-board/secure-project.md:24`: the controller consumes approval "before invoking the chip".
- `hardware/front-board/secure-project.md:63`: signing permission enforced inside the SE051C2.
- `hardware/front-board/secure-project.md:89`: "The chip refuses unauthorized signing".
- `docs/architecture/review.md:102`: Keys "reads the four wallet slots directly from the secure element".

## Reproduce

Everything lives under `hardware/stm32-measurements/cardano-keys/`, a Cargo workspace of its own:

- `core`: `no_std` derivation and signing.
- `host`: prints the known-answer lines on the development machine.
- `firmware`: the measurement image and the three size images.

Commands run from that directory inside the repository's development shell (`nix develop`).

```sh
# Independent tools: official release binaries, checksums in results/tool-checksums.txt
gh release download 4.1.0 -R IntersectMBO/cardano-addresses -p 'cardano-address-4.1.0-linux.tar.gz'
gh release download cardano-cli-11.7.0.0 -R IntersectMBO/cardano-cli -p '*x86_64-linux.tar.gz'
# On NixOS, cardano-address needs libgmp and libstdc++; run it through the glibc loader:
#   $(nix build --no-link --print-out-paths nixpkgs#glibc.out)/lib/ld-linux-x86-64.so.2 \
#     --library-path <gcc lib>/lib:<gmp>/lib:<glibc>/lib ./cardano-address "$@"

CARDANO_ADDRESS=./cardano-address CARDANO_CLI=./cardano-cli-x86_64-linux \
  known-answer/expected.sh /tmp/known-answer

cargo test -p cardano-key-core
cargo run --release -p cardano-keys-host -- "$(cat /tmp/known-answer/txid.txt)" > /tmp/host.txt
known-answer/compare.sh /tmp/known-answer/expected.txt /tmp/host.txt

cargo build --release -p cardano-keys-firmware --target thumbv8m.main-none-eabihf --bins
board/sizes.sh target/thumbv8m.main-none-eabihf/release
board/run-on-board.sh target/thumbv8m.main-none-eabihf/release/cardano-keys-firmware > /tmp/board.log
sed -E 's/^[0-9]+\.[0-9]+ ([0-9:.]+: )?//' /tmp/board.log > /tmp/board.lines
known-answer/compare.sh /tmp/known-answer/expected.txt /tmp/board.lines
```

`board/run-on-board.sh` copies the image to the board host. It holds the shared lock `/tmp/air-gap-signer-board.lock` and runs `probe-rs run --chip STM32H573II`, using probe-rs 0.32.0 from `nixpkgs#probe-rs-tools`. That writes the image to flash and prints the RTT output. It writes only flash sectors; it never mass-erases or changes option bytes. On the board host the ST-LINK USB node belongs to root, so the probe process runs under `sudo -n`.

Toolchain: Rust 1.100.0 from the repository's development shell. Crates: `ed25519-dalek` 2.2.0, `curve25519-dalek` 4.1.3, `sha2` 0.10.9, `hmac` 0.12.1, `pbkdf2` 0.12.2, `bip39` 2.2.2, `blake2` 0.10.6, `embassy-stm32` 0.6.0 (see `Cargo.lock`).

## Not verified

- **SE051 accepts only seeds.** That the SE051 accepts only a 32-byte RFC 8032 seed comes from reading NXP middleware source in the issue. It was not run on a chip.
- **SE051 release policies.** That the SE051 can gate the release of a wrapped Cardano key with its PIN retry limit and a phone-authenticated session is documented by NXP. It was not exercised with a Cardano key. Pull request 41 did not exercise lockout either.
- **Hash unit under Secure Manager.** The hash-unit figures drive the peripheral directly. Under the Secure Manager it is reachable only through the PSA Crypto API. Neither that call path's cost nor PBKDF2 support in that API was measured.
- **Wrapping, product states, tamper.** SAES wrapping with the derived hardware unique key, product states, debug authentication and tamper erase come from ST's manuals. None was exercised, because the hardware fence forbids changing option bytes and lifecycle state. The board's own product state was not read: debug and flash writes worked throughout, as they do in Open.
- **Timing scope.** The constant-time evidence covers timing on this core with the instruction cache on, eight keys and one board. It does not cover power or electromagnetic leakage, nor data caches (none on SRAM here).
- **Phrase decoding timing.** The leak in phrase decoding follows from the source; its size on the board was not resolved.
- **Stack copies.** The copy counts are lower bounds. The scalar's limb form and the HASH unit's registers were not searched.
- **Tamper pin counts.** DS14121 table 2 gives tamper pin counts per package. They are not listed here, because the Secure Manager does not allow external tampers.
- **Secure module route.** Running derivation and signing in a Secure Manager secure module was not evaluated. It needs ST's separately licensed kit.
