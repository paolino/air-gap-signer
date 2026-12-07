# Resume

State 2026-12-07 09:05 UTC: issues 59, 60, 64, 65, 67, 70, 71, 72, 77 done and closed; no seats running; next issue 73.
- Issue 59 (PR 62, 35a2c49): transactions nested deeper than 256 levels (whole transaction, embedded CBOR under any tag) are refused before decoding, identically on the Pi native path, the Pi WASM sandbox and the board.
- Issue 60 (PR 63): decoder runs in firmware on the STM32H573, output identical to the Pi.
- Issue 65 (PR 66, a904259): firmware measured at the nesting limit; cardano-keys board script runs without sudo.
- Issue 67 (PR 68, cf45d77): FUEL_LIMIT raised from 10 to 16 million (superseded by issue 64).
- Issue 64 (PR 69, merged 2ca9ca8, head d0d494d; operator chose the streaming decoder, "a streaming decoder is a saner approach and knowledge to capitalize"): the review is produced by a streaming decoder with zero heap, on the Pi WASM and native paths and in the board firmware; pallas is now only a test oracle, and the decoder-footprint port was removed. Design and measurements: `docs/dev/streaming-decoder.md`. Conway only; inputs over 16,384 bytes refused, the Pi path included. Board: 68 inputs identical to the Pi, stack at most 5,808 B, slowest 605 ms (heapsort-hostile order). Fuel: argued bound 81.4 million (input-linear 14.5, review-linear 15.7, heapsort 51.2), FUEL_LIMIT 100 million; worst measured 49.8 million (reviewer's attack). Accepted under rule 3: duplicate detection is finer than the ledger's equality (nested map and set order), so a few ledger-invalid transactions are reviewed rather than refused. Not verified: on a real Pi device (none attached).
- Issue 70 (slot time overflow at the largest slot) fixed in PR 69.

Staffing: writers Claude Opus 5.5 high; reviewers Gemini 4 Neon high through agy (operator 2026-12-04 "use gemini neon", after OpenAI content-filter blocks of the Codex Sol reviewer on hostile-input work). The Pi device is not attached anywhere; "Pi" results come from the WASM module in signer-core's sandbox on the host.

Open decisions (operator):
- Key custody for Cardano keys (tickets 10, 11, 12, 38, 39); issue 61 waits on it.

Host note: `/code` was full during issue 64 (other seats' build trees); 30 GB free after this lane's worktrees were removed.

Other open items: Lean contest branches (undecided); four old unmerged branches; issues without a milestone (6, 8, 13, 14, 21, 22, 31, 32, 36).

Parity (operator 2026-12-06, "Isn't the goal parity between pi and stm ?", then "go"): the STM32 controller must behave as the Pi signer. Tickets in milestone 1, in order: 71 shared review model (PR 76, merged 1566da0: `crates/review-model`, no_std, no alloc; Pi and simulator moved to it; board walks identical to the host on 279 inputs, stack 6,760 B; up to 171 ms per press at 64 MHz on the largest reviews), 72 kit display (PR 78, merged 774e068: `crates/review-display`, ST7789H2 over FMC at 250 MHz, turned 90° counterclockwise at the operator's request, each page written after refresh row 239 on two agreeing line-counter readings; 22,043 + 15,995 screens read back from the glass equal to the host's drawing, no torn page, smallest margin 78 rows; demo left cycling on the kit), 73 controls and PIN (next; its design fixes the pin assignment, then the operator wires an Adafruit 504 five-way switch and two 6 mm buttons, Mode and Confirm, on a breadboard; operator asked to be told when), 74 confirm and sign (waits on key custody), 75 USB link on CN17. Issue 77 (nested waiver undo counted an unread value as read and Confirm approved; filed from the 71 writer's probe) fixed in PR 76.

Disk (machine owner NOTE-001, 2026-12-06): lane builds go to `/srv/lanes/air-gap-signer/<issue>-target`, never `/code`; `/code/air-gap-signer-input` (45 GiB, merged PR 49) removed.
