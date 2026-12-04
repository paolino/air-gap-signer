# Decisions

- 2026-12-04 project owner seat taken; no project ledger existed before.
- 2026-12-04 milestone 1 founded on the operator's two questions (decoder on the board; Cardano-derived keys on the board). Plan approved by the operator: project owner coordinates; one Codex worker per measurement ticket; no auditors, deferred.
- 2026-12-04 open pull requests merged by operator order ("make sure everything is merged and up to date").
- Model and effort of the two workers: not yet decided by the operator.
- 2026-12-04 model and effort decided by the operator: Claude Opus 5.5, high, for both workers (supersedes the earlier "Codex" wording of the plan).
- 2026-12-04 udev rule for the ST-LINK committed on infrastructure main (commit 04c1028); the operator runs the switch on sesimbra. Until active, workers used sudo for the probe-rs binary only.
- 2026-12-04 both measurement tickets accepted by the project owner after checks: ticket 56 (Cardano key signing: board output equals independent Cardano tools on 22 of 22 lines; the key lives in controller RAM, the secure element can guard only release of a wrapped key) and ticket 55 (decoder: fits with changes; RAM is the limit; needs a no_std port of the libraries and a nesting bound). Merge of pull requests 57 and 58 awaits the operator.
