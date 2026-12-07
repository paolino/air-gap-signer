# The controls and the PIN on the STM32 kit

Status: design, waiting for review ([issue 73](https://github.com/paolino/air-gap-signer/issues/73)).
Nothing below is built or measured yet; every figure quoted is either from
ST's documents or from earlier measured pages, and says which.
This is the third of five steps towards parity between the Pi signer and
the STM32 controller: 71 the review model (done,
[One review model](shared-review-model.md)), 72 the kit's display (done,
[The review on the STM32 kit's display](kit-display.md)), 73 controls and
PIN, 74 confirm and sign, 75 the USB link.

## Who this is for

- **A reviewer of a transaction, holding the kit**: a five-way switch and
  two push buttons on a breadboard beside the STM32H573I-DK page the
  review on the kit's screen exactly as the Pi's joystick and its buttons
  #5 and #6 page it on the Pi: up and down move the cursor, right opens,
  left goes back, Confirm (#5 on the Pi) accepts. A press counts once,
  however much the contact bounces; a press made while a page is being
  drawn is not lost; a press already held when a screen appears does not
  act on it.
- **A reviewer entering the practice PIN**: nine moves of the switch, Mode
  restarts, a chord counts as nothing, a held direction counts once, as on
  the Pi's `--panel-trial`. The screen shows how many moves are in, never
  which.
- **The operator wiring the controls**: one table and one picture, no
  schematic, and a check program that shows on the screen which control is
  down, so each wire is confirmed by one press.
- **Whoever checks parity without the operator and without a Pi**: the Pi's
  own switch code, moved into the shared `panel-input` crate, runs the same
  switch traces on the host and on the board, and a script compares the
  two transcripts line by line.

## What the kit has, and what is wired

The kit has **no joystick**. Its only user control is the blue button B1
on PC13, high when pressed, low otherwise (UM3143 Rev 2, section 14.11 and
table 16); B2 is reset. The planned controls are therefore external: a
five-way switch (up, right, down, left; the centre unused, as on the Pi's
bonnet, where GPIO 4 is unused) and two 6 mm push buttons, Mode and
Confirm, on a breadboard, wired by the operator to the kit's ARDUINO Uno
V3 headers.

**B1 is not used.** The Pi has no seventh control to give it; it is wired
active high with its own circuit, unlike the six active-low lines; and a
control that exists only on the kit would make the kit's traces differ
from the Pi's. It stays free for later use.

## Pin assignment

Six free GPIOs on one header, in the order of the `panel-input` bits, so
the wiring follows the header from one end to the other:

| Control | `panel-input` bit | Arduino name | Header | Pin | MCU pin | Review event (as on the Pi) |
|---|---|---|---|---|---|---|
| Switch up | 0 | D2 | CN15 | 3 | PG15 | `Up` (repeats as `UpHeld` when held) |
| Switch right | 1 | D3 | CN15 | 4 | PB5 | `Open` |
| Switch down | 2 | D4 | CN15 | 5 | PG4 | `Down` (repeats as `DownHeld`) |
| Switch left | 3 | D5 | CN15 | 6 | PH11 | `Back` |
| (switch centre, unused) | 4 | — | — | — | — | — |
| Mode button | 5 | D6 | CN15 | 7 | PH10 | `Mode` (Pi button #6) |
| Confirm button | 6 | D7 | CN15 | 8 | PG5 | `Confirm` (Pi button #5) |
| Ground | — | GND | CN13 | 7 | — | the common of all six |

**Why these pins are free.** UM3143 table 32 (the kit's complete I/O
assignment) gives PG15, PB5, PG4, PH11, PH10 and PG5 one use each: the
Arduino lines D2 to D7 (table 31). None is among the pins the firmware
already uses: the display's FMC bus (PC7, PD0, PD1, PD4, PD5, PD8 to PD10,
PD14, PD15, PE7 to PE15, PF0), its tearing signal PD3, power PC6, reset
PH13 and backlight PI3 (`firmware/stm32-decoder/src/lcd.rs`); nor the
ST-LINK's SWD and trace lines (PA13, PA14, PB3) or its virtual serial port
(USART1, PA9 and PA10), all from table 32. None is supplied by the
independent I/O supply VDDIO2, which feeds only PD6, PD7, PG9 to PG14, PB8
and PB9 (RM0481 Rev 6, section 10.2, page 431), so no supply needs
enabling. D0 and D1 (USART3) are left for a serial shield, D13 (PI1)
because it also drives the green LED LD6 (table 16), and D14 and D15
(I2C1) because they are a bus.

**Pull-ups and level.** Each line is an input with the MCU's internal
pull-up, 30 to 50 kΩ, 40 kΩ typical (STM32H573xx datasheet DS14121 Rev 5,
table 59); each control connects its line to ground when pressed: **active
low, no external resistors**, as the Pi's joystick lines use the Pi's own
pull-ups (`docs/dev/prototype-rig.md`). The firmware sets each pin's mode
to input (`MODER` 00; the reset state is analog) and its pull to up
(`PUPDR` 01), after enabling the clocks of ports B and G (`RCC_AHB2ENR`
bits 1 and 6; H is already on for the display). It never drives these
pins.

### Wiring, for the operator

Use the Arduino names printed beside the headers (D2 to D7, GND). Where
a name is not printed, count pins (UM3143 table 31): CN15 is the
eight-pin digital header, pin 1 = D0 to pin 8 = D7; CN13 is the ten-pin
digital header, pin 1 = D8, and its pin 7 is GND, between D13 (pin 6)
and AVDD (pin 8). Where each header sits on the board is not stated
here: it is not in the manual's text, and the wiring check confirms
every wire anyway.

```text
  Kit (right-hand Arduino headers)            Breadboard
  ---------------------------------           ------------------------------------------
  CN13 pin 7  GND  ─────────────────────────► ground rail (−)

  CN15 pin 3  D2   ─────────────────────────► five-way switch  UP
  CN15 pin 4  D3   ─────────────────────────► five-way switch  RHT (right)
  CN15 pin 5  D4   ─────────────────────────► five-way switch  DWN (down)
  CN15 pin 6  D5   ─────────────────────────► five-way switch  LFT (left)
                                              five-way switch  COM ──► ground rail
                                              five-way switch  MID: not connected

  CN15 pin 7  D6   ─────────────────────────► Mode button,    leg A
                                              Mode button,    leg D ──► ground rail
  CN15 pin 8  D7   ─────────────────────────► Confirm button, leg A
                                              Confirm button, leg D ──► ground rail
```

```mermaid
flowchart LR
    subgraph kit["STM32H573I-DK"]
        cn15["CN15<br/>pin 3 D2, pin 4 D3<br/>pin 5 D4, pin 6 D5<br/>pin 7 D6, pin 8 D7"]
        cn13["CN13 pin 7 GND"]
    end
    subgraph board["breadboard"]
        sw["five-way switch<br/>UP · RHT · DWN · LFT<br/>COM · MID (unused)"]
        mode["Mode button<br/>6 mm, legs A and D"]
        conf["Confirm button<br/>6 mm, legs A and D"]
        rail(["ground rail"])
    end
    cn15 -->|"D2 to UP, D3 to RHT,<br/>D4 to DWN, D5 to LFT"| sw
    cn15 -->|"D6 to leg A"| mode
    cn15 -->|"D7 to leg A"| conf
    sw -->|"COM"| rail
    mode -->|"leg D"| rail
    conf -->|"leg D"| rail
    cn13 -->|"one wire"| rail
```

- **The five-way switch.** The terminal names are those most breakout
  boards print (`COM`, `UP`, `DWN`, `LFT`, `RHT`, `MID`); for a bare part,
  its datasheet's names for the same contacts. Mount it with UP towards
  the top of the kit's screen. If the part has extra pins (`SET`, `RST`),
  leave them unconnected.
- **The 6 mm buttons.** Each has four legs in two pairs that are always
  connected to each other; the press joins the pairs. Seat each button
  across the breadboard's centre channel and use **two diagonally
  opposite legs** (A and D): they are in different pairs whatever the
  button's orientation.
- **Mistakes the check catches**: a wire on the wrong pin, a switch
  rotated a quarter turn, a button wired on two legs of the same pair (it
  reads pressed all the time or never), a missing ground (nothing ever
  reads pressed). See [The wiring check](#the-wiring-check).

## The wiring check

A firmware image of its own, `kit-controls-check`, flashed over the
ST-LINK. It draws, through `review_display`, six rows (Up, Right, Down,
Left, Mode, Confirm), each highlighted while its line reads low, and a
header saying what to do; it prints each change over RTT:

```text
LEVELS idle=ok                      # nothing pressed: all six read high
STEP up count=0/10                  # the screen asks for Up, ten presses
PRESS up n=1 press_edges=<n> press_bounce_us=<µs> release_edges=<n> release_bounce_us=<µs> held_ms=<ms>
WIRING expected=up closed=left      # only when the wrong line closes
```

1. **At start, nothing pressed**: every line must read high. A line that
   reads low names a wire touching ground or a button wired on one pair;
   the screen lists it in red.
2. **Guided presses**: the header asks for each control in turn, ten
   presses each at about one per second, and counts them. The first press
   of each control is its wiring check: if another line closes, the
   screen says which (`Up expected, Left closed`) and the step does not
   advance until the right one is pressed. The ten presses of each control
   are the bounce measurement below.

## Reading the lines

```mermaid
flowchart TB
    sw["switch contacts<br/>(six lines, active low)"] -->|"GPIO input,<br/>internal pull-up"| tick["SysTick interrupt,<br/>every 1 ms:<br/>read PB, PG, PH"]
    tick -->|"only when the levels changed:<br/>(millisecond, six levels)"| queue[("queue of changes<br/>512 entries, overflow counted")]
    queue --> lines["panel_input::lines<br/>changes to edges and levels"]
    lines -->|"review"| press["panel_input::press<br/>(the Pi's qualifier, moved)"]
    lines -->|"PIN"| settle["panel_input::settle<br/>(the Pi key trial's rule, moved)"]
    press -->|"ButtonEvent"| review["review_model::Review::handle"]
    settle -->|"settled contacts"| pin["panel_input::PinEntry::sample"]
    review -->|"view(&mut Page)"| page["review_display::Page<br/>drawn on the panel"]
    pin -->|"count only"| page
```

**Sampling, not interrupts on edges.** A timer interrupt every
millisecond (SysTick, from the 250 MHz core clock) reads the three ports'
input registers and, when the six levels differ from the last reading,
appends one entry, the millisecond and the six levels, to a queue. The
main loop takes entries from the queue. Contact bounce shorter than a
millisecond is never seen; longer bounce appears as a few changes, which
the qualifiers below ignore exactly as they ignore it on the Pi. At most
one entry per millisecond can be appended, whatever the switches do, so
the queue's growth is bounded by the time the main loop spends away from
it.

**A page being drawn cannot lose a press or a release.** The interrupt
preempts the drawing (the display's writes are processor stores to the
FMC; a pause between two of them is harmless), so every change is in the
queue with the millisecond it happened, whatever the main loop is doing.
The longest the main loop stays away from the queue is one press's work:
the Pi's 100 ms settling wait after each screen (kept, see below), the
model's slowest press (43.8 ms measured on the board, kit-display page),
the wait for the refresh (at most 16.5 ms) and the slowest page (20.7 ms):
181 ms, so at most 181 entries; the queue holds 512. Should it ever
overflow, the entry is dropped and counted, and the press qualifier is
re-armed: it then waits for all controls released before accepting
anything, so an overflow can lose a press but never invent one. The board
replay below reports the overflow count and the deepest the queue got,
and has a built-in control that shows a lost press is detected.

**Cost**: one interrupt per millisecond of three register reads and a
compare, expected under a microsecond each (measured and reported). A
page's bands are written against the panel's refresh with a margin of 78
lines, about 3.8 ms (kit-display page); the interrupt cannot erode it, and
the tear counters already reported per page will show it if it does.

### Two qualifiers, both the Pi's code

**Review: the Pi's press qualifier, moved, not copied.** On the Pi,
`crates/signer-pi/src/buttons.rs` turns the kernel's time-stamped edges
into review events: after each screen it waits 100 ms (`SETTLE`), arms
only after every control has been released for 20 ms (`DEBOUNCE`), takes
a press that stays without another edge for 20 ms and is still down,
discards a press that began before arming, a chord, or a pulse, and
repeats a held up or down after 400 ms and then every 120 ms. That logic
is already written against a source of edges (`EdgeSource`: now, an edge
within a time, a line pressed, all released). It moves into
`panel-input` as `panel_input::press`, generic over the source's error
type, with lines named by their `panel-input` bit instead of the Pi's
GPIO numbers; the Pi's `GpioButtons` implements the moved trait, mapping
its GPIO numbers to bits at its edge (one table, replacing the three the
Pi has today: `buttons::LINES`, `joystick_pin::CONTACTS` and
`pin_enrollment::BITS`); its tests move with it, unchanged but for the
line names. The board implements the same trait over the queue
(`panel_input::lines`: an edge is a bit that changed between two
entries, time stamped with the entry's millisecond; "pressed" and
"released" read the latest levels). The constants stay the Pi's,
including the 100 ms settling wait: it was set for the Pi's framebuffer,
but it is also what discards a press queued while the screen changed, and
a different value on the board would make the same trace give different
events.

**PIN: the Pi's sequence rules, and the key trial's settling rule.**
`PinEntry::sample` is unchanged and shared already. What feeds it differs
on the Pi today: `--panel-trial` asks the kernel to debounce the lines
(20 ms) and polls every 10 ms; the key trial (`pin_enrollment::enter`,
which guards the signing PIN) reads raw levels every 10 ms and passes a
reading on only once it has stood for 20 ms, a chord at once. The board
uses the key trial's rule, moved into `panel-input` as
`panel_input::settle` and called by the key trial from there. It also
replaces the kernel's debounce in `--panel-trial`, so the Pi has one PIN
settling rule instead of two (proposed; see [Decisions](#decisions)). On
the board the rule is fed from the queue: for each change, the previous
levels are offered at the millisecond before it, then the new levels at
its own; when the queue is empty, the current levels at the current
millisecond. A position held for 20 ms is therefore seen even when the
main loop was drawing the count for the whole of it.

### Bounce, measured on the board

In `kit-controls-check`'s guided step the main loop does nothing but read
the three input registers in a tight loop, time stamped by the cycle
counter (4 ns), so every edge longer than the loop's period (expected
well under a microsecond; the program prints the measured period) is
recorded. A transition's bounce is the time from its first edge to the
last edge before the line stays unchanged for 10 ms; the program prints,
per press, the edge counts and the bounce of the press and of the
release, and per control the largest of ten. The screen is redrawn only
once a release has settled; a press that begins during a redraw is marked
and left out of the figures.

The operator presses each control ten times, about one per second, as the
screen asks: sixty presses, about two minutes. The figures decide one
thing: the Pi's 20 ms settling holds on the kit's parts if every bounce is
well under 20 ms. If a part bounces longer, that is a finding reported
with its figures, not a constant quietly changed.

## Paging the review and entering the PIN on the board

The kit's demo (`kit-demo`) becomes the Pi demo's loop
(`crates/signer-pi/src/bin/demo.rs`, `run`): draw the review's page, wait
for an event from `panel_input::press`, give it to `Review::handle`,
draw again; on `Confirmed` or `Rejected` a message, then any control
starts the review again. Built with the PIN practice
(`just stm32-kit-demo <name> pin`), it first runs the Pi's practice trial
(`joystick_pin::verify_practice_sequence`): nine moves to set, the same
nine to repeat, "No match" until they match, the count drawn after each
move as on the Pi ("3/9 moves. …"). The automatic two-second walk of
issue 72 is removed from the demo; the walk stays in the report image.

```mermaid
sequenceDiagram
    participant S as switch
    participant T as SysTick interrupt
    participant Q as queue
    participant M as main loop
    participant L as panel
    M->>L: draw page n (up to 20.7 ms)
    S->>T: contact closes, bounces
    T->>Q: (t, levels) on each change, during the drawing
    M->>M: page n written, then the settling wait to 100 ms
    M->>Q: take entries: edges with their milliseconds
    Note over M: arm once all released for 20 ms<br/>press older than the arming discarded<br/>press stable for 20 ms and still down: event
    M->>M: Review::handle(event)
    M->>L: draw page n + 1
```

## Pi switch traces, replayed on the board

No Pi is attached anywhere, so **no trace is recorded on a Pi**. The
traces are written or generated on the host and their expected results
are **produced by the Pi's code on the host**: the press qualifier and the
settling rule are the Pi's own code, moved into `panel-input` and still
run by the Pi. A later Pi session could record traces with the same
format; that is not part of this issue.

**A trace** is a list of level changes, the queue's own format, one per
line: the millisecond and the controls down from then on, by letter (`U`
up, `R` right, `D` down, `L` left, `M` Mode, `C` Confirm, `.` none),
then `end` and a final millisecond:

```text
trace review a-fresh-bouncing-press-is-accepted-once-after-settling
140 C
144 .
150 C
198 .
350 M
end 1000
```

**The corpus**:

- every case the Pi's press tests already pin
  (`crates/signer-pi/src/buttons/tests.rs`: late delivery, presses held
  across a screen, bounce, pulses, chords, held repeats, quick taps) and
  the PIN tests (`panel-input`'s and the key trial's), written as trace
  files under `crates/panel-input/traces/`, each with the events its test
  asserts;
- review traces that page the Pi demo's sample review to `Confirmed` and
  to the end of every detail page;
- PIN traces: set, repeat, mismatch, restart with Mode, chords, held
  directions, bounce on every move;
- generated traces: a seeded generator in `panel_input::replay` (presses
  of random length with random bounce, chords, holds past the repeat
  delay, gaps near 20 ms and near the settling wait). The board runs the
  same generator with the same seeds, so the generated traces are
  identical on both sides without a file.

**The replay** (`panel_input::replay`, a `no_std` module under a
feature) runs a trace against a clock it advances itself: changes are
offered to `panel_input::lines` at their milliseconds, the qualifiers run
unchanged, review events go to `Review::handle` over the Pi demo's sample
review (moved out of `demo.rs` into a JSON file the Pi demo and both
replays include), PIN events to `PinEntry` and the practice trial. Its
transcript is one line per trace: its events with their milliseconds,
the outcome, and a digest (FNV-1a, 64 bits) of every screen written. The
format, with the first trace's events as the Pi's test fixes them and the
other values placeholders:

```text
REPLAY review a-fresh-bouncing-press-is-accepted-once-after-settling events=Confirm@170,Mode@370 outcome=continue screens=<n> digest=<16 hex>
REPLAY pin set-and-repeat events=progress1@<ms>,…,complete@<ms>,progress1@<ms>,…,complete@<ms> outcome=match screens=<n> digest=<16 hex>
```

```mermaid
flowchart TB
    subgraph host["host, every CI run"]
        traces["trace files<br/>+ seeded generator"] -->|"changes"| hreplay["panel_input::replay<br/>clock advanced by the trace"]
        hreplay -->|"one line per trace"| htx["host transcript"]
        hreplay -->|"events"| asserts["each written trace's<br/>expected events"]
    end
    subgraph boardrun["board run, kit-replay image"]
        btraces["same trace files, compiled in<br/>+ same generator"] -->|"pass 1"| breplay["panel_input::replay<br/>(Cortex-M33)"]
        btraces -->|"pass 2"| realtime["the demo's loop in real time:<br/>levels fed to the SysTick sampler,<br/>every page drawn on the panel"]
        breplay -->|"one line per trace"| btx["board transcript (RTT)"]
        realtime -->|"one line per trace"| rtx["real-time transcript (RTT)"]
    end
    htx -->|"expected"| cmp{"compare-replay.sh<br/>line by line, counts equal"}
    btx -->|"must equal"| cmp
    rtx -->|"must equal"| cmp
```

On the board, the image `kit-replay` runs two passes:

1. **The same code, on the M33**: the replay above, the clock advanced by
   the trace. Its transcript must equal the host's, line for line. It
   reports the time each event takes (the model's handling and the
   screen's writing, in cycles) and the stack used (the unused stack is
   painted and the deepest write found, as the report image does).
2. **In real time, with the panel**: the demo's loop itself (the same
   function `kit-demo` runs), where the only change is that the SysTick
   interrupt reads the trace's level at the current millisecond instead
   of the three input registers. Every page is drawn on the panel as in
   the demo. The transcript must again equal the host's. This is the
   check that drawing loses nothing: changes arrive during the drawing as
   they would from fingers. Traces for this pass keep every change at
   least 2 ms away from the settling and debounce boundaries, where the
   real main loop's position within a millisecond could legitimately
   decide a tie; the boundary cases run in pass 1. It reports the queue's
   deepest level and the overflow count (must be 0), the slowest event
   with its page, and the stack.

**Can fail, and is shown failing** (recorded before relying on it):

- the host's written traces against their expected events: red against
  the qualifier with its 20 ms settling check removed, and against a
  qualifier that accepts a press older than the arming;
- `compare-replay.sh` against a copy of a board report with one event's
  millisecond changed, with one line missing, and with an empty report
  (it must refuse a transcript of zero lines);
- the real-time pass has a built-in control, run every time: a few traces
  replayed with the SysTick interrupt masked while each page is drawn
  (changes during the drawing are then lost); its transcript must
  **differ** from the host's, or the run reports the control failed.

## The PIN stays secret on the board

The sequence is never printed, drawn or logged. By construction: the
practice trial draws only the count; the firmware's RTT lines during PIN
entry carry only counts and the match result; the raw-level `TRACE` lines
the demo prints while the review is paged (below) are switched off for
the whole of PIN entry; the sequence stays in `PinEntry`'s zeroised
buffer and is compared with the set one, never copied out.

**The test**: two PIN traces with the same timing, the same chords and
the same restarts, but different directions, must produce byte-identical
observable output: every screen written (its digest) and every
transcript and RTT line, on the host and on the board. Equal output for
different secrets means the output carries nothing of the secret. It is
shown able to fail with a built-in control: the same pair run once more
with a screen function that appends the last move's letter to the count
line; the outputs must differ, or the run reports the control failed. In
the operator's PIN session the RTT log is checked mechanically for any
`TRACE` line between the PIN's start and its end: there must be none.

## What the operator sees and does

Only after this design is approved. Each step that needs a person is
announced through the parent with its length; no step waits on a prompt
in a terminal.

| Step | The operator does | The operator sees | About |
|---|---|---|---|
| Wiring | wires the six controls and ground as the table and picture say, with the kit unplugged | — | 15 min |
| Wiring check and bounce | plugs the kit in; with nothing pressed, reads the screen; presses each control ten times at about one per second as the header asks | six rows, highlighted while pressed; the count; any wrong wire named on the screen in red; "Done" and the largest bounce per control | 3 min |
| Paging the review by hand | with the demo flashed, pages the sample review: down through every row, right on each address to read it whole, left back, Confirm once nothing is left | each press moves one row or opens one entry; nothing skipped or doubled; "Confirmed" at the end | 3 min |
| PIN entry | sets nine moves of their choice (not a real PIN), repeats them wrongly once, then rightly | "0/9 moves" counting up, "No match", then the review | 2 min |

The board's RTT log of the paging session carries `TRACE` lines (the
sampler's changes from the operator's real presses) and `EVENT` lines.
The host replays those recorded changes through the shared code and must
produce the same events: real switch traces, recorded on the board,
replayed to the same results on the host. The operator's own report
("each press moved one row") is what only eyes can add.

## Where the code lives

| Part | Where | What changes |
|---|---|---|
| Press qualifier | `crates/panel-input/src/press.rs`, from `crates/signer-pi/src/buttons.rs` | moved: `EdgeSource` (error type generic), `arm`, `wait_fresh`, `wait_with_repeat`, the constants, the bit-to-event table; tests moved from `buttons/tests.rs` |
| Settling rule | `crates/panel-input/src/settle.rs`, from `key_trial/pin_enrollment.rs` | moved; the key trial and `--panel-trial` call it |
| Changes to edges | `crates/panel-input/src/lines.rs` | new: the queue's entries as an `EdgeSource` and as settled contacts, over a small trait the board and the replay implement |
| Replay | `crates/panel-input/src/replay.rs` (feature `replay`), `tests/replay.rs`, `traces/` | new: trace parser, seeded generator, virtual clock, transcript; host tests |
| Pi | `crates/signer-pi/src/buttons.rs`, `bin/demo/joystick_pin.rs`, `key_trial/pin_enrollment.rs`, `bin/demo.rs` | use the moved code; one GPIO-to-bit table; the sample review to a JSON file |
| Board | `firmware/stm32-decoder/src/controls.rs`; `src/bin/kit-controls-check.rs`, `kit-replay.rs`; `kit-demo.rs` | new: pins, SysTick sampler, queue, the board's source; the check and replay images; the demo made interactive; `scripts/compare-replay.sh` |
| Dependencies | `crates/panel-input/Cargo.toml` | `review-model` (for `ButtonEvent` and, under `replay`, `Review`); no new external crate. The firmware's queue is a fixed array behind the `critical-section` mutex `cortex-m` already provides |
| Recipes | `justfile` | `stm32-controls-check`, `stm32-replay-on-board`, `stm32-kit-demo <name> [pin]` |

## Decisions

| Decision | Chosen | Rejected, and why |
|---|---|---|
| Which controls | external five-way switch and two buttons, as planned | B1 alone (one control cannot page a tree); the touch panel (no Pi equivalent, eyes-on) |
| Which pins | D2 to D7 on CN15, ground on CN13 pin 7 | pins spread over CN13 and CN15 so each has its own edge interrupt line (PB5 and PG5 share line 5): edge interrupts are not used, and one header is simpler to wire; the STMod+ connector (its SPI lines feed the Wi-Fi module, table 14) |
| Pull-ups | internal, active low | external resistors (more wiring for nothing the 40 kΩ internal pull-up lacks at breadboard lengths); series resistors against a firmware fault (the pins are never outputs) |
| Reading | 1 ms sampling interrupt into a queue of changes | an interrupt per edge (a bouncing contact makes bursts of interrupts and needs distinct edge lines); polling from the main loop (stops while a page is drawn: a press can be lost) |
| Review qualifier | the Pi's, moved into `panel-input` | a new qualifier for the board (two codes to keep equal, and the traces would test only one) |
| Settling wait on the board | the Pi's 100 ms | a shorter wait now that drawing is synchronous (same traces would give different events; revisit with the front board, on both) |
| PIN settling | the key trial's rule, moved, also used by `--panel-trial` | keep the kernel's debounce in `--panel-trial` (two rules on the Pi for one job; the board could match only one of them). Changes the Pi's trial without a Pi to run it on: the host tests cover the rule, the Pi's GPIO side is unchanged |
| Expected results | produced by the Pi's code on the host | recorded on a Pi (none attached) |
| Secrecy evidence | equal output for different sequences, with a leaking control | searching the output for the sequence (cannot list every encoding) |

## Test-first order

1. The trace files and `tests/replay.rs` against a `panel_input::replay`
   that returns no events; the moved press tests against `press` before
   the move (the Pi still on its own copy): red, recorded.
2. The move (press, settle), the Pi switched to it, `lines` and `replay`;
   the host tests green; the failing controls recorded.
3. `compare-replay.sh` and the `kit-replay` image committed, run on the
   board against a firmware whose source returns no changes: red,
   recorded. Then the sampler; the board run green; time per event and
   stack.
4. `kit-controls-check` and the interactive `kit-demo`; the operator
   sessions, each only after the parent's note that the wiring is done.
5. This page updated to what was built and measured; the board left on
   the demo; `NOTE board shows`.

**Board runs planned** (budget 12): `kit-replay` red then green (2), a
repeat after any fix (1), the wiring check session (1), the paging and PIN
session (1), the final demo flash (1): six, leaving six.

## Not verified by this design

- **No Pi**: the traces' expected results come from the Pi's code run on
  the host, not from a Pi. Whether the Pi's kernel delivers edges as the
  host traces assume is what the Pi's own tests already assume.
- **The Pi's `--panel-trial` with the moved settling rule** is not run on
  a Pi in this issue.
- **The switch part** is unknown until the operator wires it; its
  terminal names here are the common breakout's, and the wiring check is
  what confirms them.
- **Bounce** is measured on these parts, on this breadboard, at the
  operator's pressing; other parts or a worn switch may bounce longer.
- **The front board's joystick** replaces the breadboard later; its pins
  are another issue's.
