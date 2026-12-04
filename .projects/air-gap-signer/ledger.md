# air-gap-signer — project ledger

Project: a signing device for Cardano (and other chains). A controller board reviews a transaction, the owner confirms with physical controls, a paired phone supplies a second factor, and a secure element signs. Home repository: https://github.com/paolino/air-gap-signer

Owner window: tmux session `air-gap-signer` (taken 2026-12-04; not yet in `0-projects`).

## Milestones

| # | State | Outcome | Epics |
|---|---|---|---|
| 1 | ACTIVE, founded 2026-12-04 | Cardano signing on the STM32 controller: measure whether the decoder fits the board, and how Cardano-derived keys are signed and held | tickets 55, 56; related 10, 11, 12, 38, 39 |

Milestone link: https://github.com/paolino/air-gap-signer/milestone/1

## Not in a milestone (state on 2026-12-04)

- Lean formalization: the toolchain and plan landed (pull request 53). Two competing formalizations exist as unmerged branches, `design/lean-contest-astra` (12 of 14 proved) and `design/lean-contest-neon` (14 of 14 proved); the judge's scorecard is in `~/.orch-runtime/air-gap-signer/lean-bakeoff/`. Neither is accepted.
- Bluetooth CLI and Pi signer preprod release: shipped (pull request 54).
- Older design branches: several unmerged branches predate the current design (see `resume.md`).
- Issues without a milestone: 6, 8, 13, 14, 21, 22, 31, 32, 36.
