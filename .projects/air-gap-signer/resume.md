# Resume

State 2026-12-04 15:31 UTC: measurement pull requests 57 and 58 merged (issues 55, 56 closed). ST-LINK udev rule live on sesimbra (infrastructure 32f0e47; probe readable without sudo). Follow-up tickets filed: 59 nesting bound, 60 decoder in firmware, 61 wrapped-key release design.

Running: issue 59 (pull request 62) and issue 60 (pull request 63), each a writer plus a reviewer (see session.md). Review cycle: writer journals REVIEW-REQUESTED / PROOF-COMPLETE; the project owner forwards the head to the reviewer's inbox; the reviewer's verdict returns to the writer's inbox; acceptance note, then COMPLETE.

Open decisions (operator):
- The nesting limit number: the issue 59 writer will raise it as Q-001-nesting-limit with mainnet evidence.
- Key custody for Cardano keys (tickets 10, 11, 12, 38, 39); issue 61 waits on it.

Small follow-up: drop `sudo -n` from `hardware/stm32-measurements/cardano-keys/board/run-on-board.sh` (now unnecessary).

Other open items: Lean contest branches (undecided); four old unmerged branches; issues without a milestone (6, 8, 13, 14, 21, 22, 31, 32, 36).
