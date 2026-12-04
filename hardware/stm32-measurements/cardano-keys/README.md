# Cardano key signing on the STM32H573: measurement code

Derives Cardano wallet keys from a public test recovery phrase and signs with them on the STM32H573I-DK. The results are compared with `cardano-address` and `cardano-cli`. The method, results and commands are on the report page, [docs/dev/stm32-cardano-key-signing.md](../../../docs/dev/stm32-cardano-key-signing.md).

| Path | What it is |
|---|---|
| `core/` | `no_std` library: CIP-3 master key, BIP32-Ed25519 derivation, extended-key signing, addresses; unit tests on published vectors |
| `host/` | prints the known-answer lines on the development machine |
| `firmware/` | board image that measures everything, plus three images used only for flash size |
| `known-answer/` | `expected.sh` (independent tools) and `compare.sh` |
| `board/` | `run-on-board.sh` (flash and run under the board lock), `sizes.sh` |
| `results/` | the board log, expected lines, controls, sizes and tool checksums behind the report |
