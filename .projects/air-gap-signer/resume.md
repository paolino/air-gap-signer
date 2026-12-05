# Resume

State 2026-12-05 11:10 UTC: issues 59, 60, 65, 67 done and closed; no seats running.
- Issue 59 (PR 62, 35a2c49): transactions nested deeper than 256 levels (whole transaction, embedded CBOR under any tag) are refused before decoding, identically on the Pi native path, the Pi WASM sandbox and the board.
- Issue 60 (PR 63): decoder runs in firmware on the STM32H573, output identical to the Pi.
- Issue 65 (PR 66, a904259): firmware measured at the limit; at 256 levels worst stack 15,496 B (of 44,936), heap 64,720 B (of 576 KiB), 12-16 ms; 257 refused in at most 1.5 ms. cardano-keys board script runs without sudo.
- Issue 67 (PR 68): the nesting walk tipped the Pi WASM decoder over its 10 million fuel budget (decoder already at 97.6%). FUEL_LIMIT raised to 16 million; worst case for inputs up to 16,384 bytes 14.72 million (8% margin). The Pi path does not enforce the 16,384-byte size limit; the bound assumes it.

Staffing: writers Claude Opus 5.5 high; reviewers Gemini 4 Neon high through agy (operator 2026-12-04 "use gemini neon", after OpenAI content-filter blocks of the Codex Sol reviewer on hostile-input work). The Pi device is not attached anywhere; "Pi" results come from the WASM module in signer-core's sandbox on the host.

Open decisions (operator):
- Issue 64 (board heap exhaustion by many assets): option 1, a shared asset limit before decoding, or option 2, a streaming decoder.
- Key custody for Cardano keys (tickets 10, 11, 12, 38, 39); issue 61 waits on it.

Possible follow-ups (not filed): the Pi path does not enforce the 16,384-byte transaction size; a cheaper nesting walk would shorten board time.

Other open items: Lean contest branches (undecided); four old unmerged branches; issues without a milestone (6, 8, 13, 14, 21, 22, 31, 32, 36).
