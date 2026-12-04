# Product premises (dated, with source)

- 2026-12-04, operator: the STM board is attached on host `sesimbra`. Not verified from here.
- 2026-12-04, repository: the target controller is an STM32H573 (kit STM32H573I-DK) with an SE051C2 secure element on a click board; bill of materials in `hardware/front-board/stm32-prototype-bom.md`.
- 2026-12-04, source reading (earlier session, not run on a chip): the SE051 accepts only a 32-byte standard Ed25519 seed; a Cardano-derived 64-byte key cannot be loaded and the chip cannot derive Cardano keys.
- 2026-11-26, rig measurement (pull request 41): on a Raspberry Pi rig with an SE051C2 (applet 7.2.0) and disposable keys, chip-enforced signing permissions, secure channel and PIN retry limit work for plain Ed25519 keys.
- No users, funds, announcements or public commitments are recorded. The device is a prototype.
