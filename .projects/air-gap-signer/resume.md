# Resume

State 2026-12-04 20:17 UTC: issues 59 and 60 done and closed.
- Issue 60 (pull request 63, merged 0775506): decoder runs in firmware on the STM32H573; output byte-identical to the Pi on 10 inputs.
- Issue 59 (pull request 62, merged 35a2c49): transactions nesting deeper than 256 levels (whole transaction, embedded CBOR under any tag) are refused before decoding, with the same reason on the Pi native path, the Pi WASM sandbox and the board. Board at 256 levels: stack 12,936 B, heap high-water 64,064 B.
- No seats running; window 2 closed; worktrees and branches removed.

Staffing change (operator, 2026-12-04, "use gemini neon"): the issue 59 Codex Sol reviewer was blocked twice by OpenAI's cybersecurity content filter; it was replaced by Gemini 4 Neon high through `agy --dangerously-skip-permissions --model gemini-4-neon-high`. It found a real bypass (non-tag-24 embedded CBOR) that the repair fixed.

Open decisions (operator):
- Issue 64 (heap exhaustion by many assets): option 1, a shared asset limit before decoding, or option 2, a streaming decoder.
- Key custody for Cardano keys (tickets 10, 11, 12, 38, 39); issue 61 waits on it.

Follow-ups: drop `sudo -n` from `hardware/stm32-measurements/cardano-keys/board/run-on-board.sh`; firmware stack and heap at 256 levels inside the firmware decoder of issue 60 (deferred from 60).

Other open items: Lean contest branches (undecided); four old unmerged branches; issues without a milestone (6, 8, 13, 14, 21, 22, 31, 32, 36).
