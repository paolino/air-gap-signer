# The controls and the PIN on the STM32 kit

Status: built; the board replay measured; the operator's sessions (wiring
check, bounce, paging and PIN by hand) still to come
([issue 73](https://github.com/paolino/air-gap-signer/issues/73), design
approved after two reviews). Figures not in [Results](#results) are from
ST's documents or earlier measured pages, and say which.
This is the third of five steps towards parity between the Pi signer and
the STM32 controller: 71 the review model (done,
[One review model](shared-review-model.md)), 72 the kit's display (done,
[The review on the STM32 kit's display](kit-display.md)), 73 controls and
PIN, 74 confirm and sign, 75 the USB link.

## Results

| | Measured | How |
|---|---|---|
| The Pi's code, shared | the Pi's press qualifier and its key trial's settling rule moved into `panel-input`; the Pi calls them from there (its 77 tests pass, the old copy deleted in the same change); the PIN trial (`verify_practice_sequence`) and the count's text moved too | `cargo test --workspace` |
| Traces on the host | 56 traces: 24 written (12 review traces from the Pi's press tests, 1 with a control down from the start, 2 paging the sample review to Confirmed and through a held down's repeats, 9 PIN traces; 3 of them need the drawing to lose nothing) and 32 generated from seeds; every written trace gives the events it expects, milliseconds included | `tests/replay.rs`; seen failing against stubs, and against four broken versions: a press not settled for 20 ms, a press older than the arming accepted, chords made to wait, the previous levels offered a millisecond early |
| The Pi's polling | the same PIN moves, restarts and match as the board's feed on every PIN trace whose positions all stand at least 31 ms | `tests/replay.rs` |
| The same code on the M33 | all 56 transcript lines equal to the host's, milliseconds included; the slowest trace 1,416,889 cycles; stack 16,280 B | board run 5, pass 1 |
| In real time, every page drawn | all 56 lines equal to the host's, milliseconds included; no change lost; the queue at most 7 changes deep (of 512); the slowest event to its page written 5,559,890 cycles (22.2 ms, the wait for the refresh included), the slowest page 5,427,554 cycles (21.7 ms); 0 tear crossings; stack 17,528 B | board run 5, pass 2, `compare-replay.sh` (run 3 gave the same on the 55 traces it had) |
| Drawing loses nothing | with the sampler blind while drawing, all 3 traces that need the drawing give other results (the held down repeats on; a 21 ms move is lost; a 2 ms chord is missed and the move counts); each change fell inside a drawing (pages drawn 320–328 ms and 320–338 ms around moves at 321 ms, 560–576 ms around a release at 561 ms) | board runs 3 and 5, `MASKED`, `DRAWTIME` lines |
| The PIN stays secret | the pair of PINs with the same timing gives the same report and the same pages drawn, on the host and through the demo's loop on the board; a screen showing the last move, and the changes logged, are both told apart; after every matched trial the queue and the source hold nothing; the scan sees 9 changes in a queue still holding them | `tests/replay.rs`; board runs 3 and 5, `SECRECY`, `RESIDUE` lines |
| The comparison can fail | `compare-replay.sh` refuses a report with one millisecond changed, a line missing, empty, changes lost, the blind replay equal to the host, a leak not told apart, residue after a match, an empty host transcript, a stray line during a PIN entry, a tear crossing; on the board, run 1 (the source dropping every change) and run 4 (a trace's change at millisecond 0 dropped) fail it | `handoffs` of the issue's run; board run 1 |
| Bounce, the wiring, by hand | to come: the operator's sessions | |

## Who this is for

- **A reviewer of a transaction, holding the kit**: a five-way switch and
  two push buttons on a breadboard beside the STM32H573I-DK page the
  review on the kit's screen exactly as the Pi's joystick and its buttons
  #5 and #6 page it on the Pi: up and down move the cursor, right opens,
  left goes back, Confirm (#5 on the Pi) accepts. A press counts once,
  however much the contact bounces. A press that begins before a new
  screen is ready (while it is drawn, or within the settling time after
  it) is ignored on purpose, as on the Pi; everything else the contacts do
  while a page is drawn is still seen at the millisecond it happened: a
  held direction stops repeating when it is let go, and a PIN move made
  while the count is redrawn still counts.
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
  transcripts line by line, milliseconds included.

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

| Control | `panel-input` bit | Silkscreen name | Header | Pin | MCU pin | Review event (as on the Pi) |
|---|---|---|---|---|---|---|
| Switch up | 0 | D2 | CN15 | 3 | PG15 | `Up` (repeats as `UpHeld` when held) |
| Switch right | 1 | D3/PWM | CN15 | 4 | PB5 | `Open` |
| Switch down | 2 | D4 | CN15 | 5 | PG4 | `Down` (repeats as `DownHeld`) |
| Switch left | 3 | D5/PWM | CN15 | 6 | PH11 | `Back` |
| (switch centre, unused) | 4 | — | — | — | — | — |
| Mode button | 5 | D6/PWM | CN15 | 7 | PH10 | `Mode` (Pi button #6) |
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
(I2C1) because they are a bus. The reviewer checked the same six nets
against the kit's schematics (MB1677-C02 and MB1677-D01): each joins only
the MCU and the header, with no solder bridge, resistor or LED.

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

**The Arduino headers are on the bottom side of the kit**, the side
without the screen (UM3143 Rev 2, figure 5, page 10; the top side,
figure 4, has none). Turn the kit over so the bottom side faces you with
its printing upright: CN13 (ten sockets) and CN15 (eight sockets) run in
one line along the top edge, CN13 on the left, CN15 on the right. Each
socket's name is printed beside it. Both headers count **from right to
left**:

```text
  bottom side, printing upright, top edge of the board:

        CN13 (10 sockets)                                      CN15 (8 sockets)
  D15/SCL D14/SDA AVDD GND D13 D12 D11 D10 D9/PWM D8     D7 D6/PWM D5/PWM D4 D3/PWM D2 D1/TX D0/RX
  pin 10  9       8    7   6   5   4   3   2      1      8  7      6      5  4      3  2     1
                       ^                                 ^  ^      ^      ^  ^      ^
                     ground                         Confirm Mode  left  down right  up
```

Use the sockets named **D2, D3/PWM, D4, D5/PWM, D6/PWM, D7** on CN15 (the
six left-most of its eight, leaving D1/TX and D0/RX at its right end
empty) and **GND** on CN13 (its fourth socket from the left).

```text
  Kit sockets (bottom side)                   Breadboard
  -------------------------                   ------------------------------------------
  CN13 GND     ─────────────────────────────► ground rail (−)

  CN15 D2      ─────────────────────────────► five-way switch  UP
  CN15 D3/PWM  ─────────────────────────────► five-way switch  RHT (right)
  CN15 D4      ─────────────────────────────► five-way switch  DWN (down)
  CN15 D5/PWM  ─────────────────────────────► five-way switch  LFT (left)
                                              five-way switch  COM ──► ground rail
                                              five-way switch  MID: not connected

  CN15 D6/PWM  ─────────────────────────────► Mode button,    leg A
                                              Mode button,    leg D ──► ground rail
  CN15 D7      ─────────────────────────────► Confirm button, leg A
                                              Confirm button, leg D ──► ground rail
```

```mermaid
flowchart LR
    subgraph kit["STM32H573I-DK, bottom side"]
        cn15["CN15<br/>D2, D3/PWM, D4<br/>D5/PWM, D6/PWM, D7"]
        cn13["CN13 GND"]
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
  the top of the kit's screen, as the screen is read. If the part has
  extra pins (`SET`, `RST`), leave them unconnected.
- **The 6 mm buttons.** Each has four legs in two pairs that are always
  connected to each other; the press joins the pairs. Seat each button
  across the breadboard's centre channel and use **two diagonally
  opposite legs** (A and D): they are in different pairs whatever the
  button's orientation.
- **Mistakes the check catches**: a wire in the wrong socket, a switch
  rotated a quarter turn, a button wired on two legs of the same pair (it
  reads pressed all the time or never), a missing ground (nothing ever
  reads pressed). See [The wiring check](#the-wiring-check).

## The wiring check

A firmware image of its own, `kit-controls-check`, flashed over the
ST-LINK. It draws, through `review_display`, six rows (Up, Right, Down,
Left, Mode, Confirm) and a header saying what to do. A row is highlighted
once its line's press has settled and cleared once its release has
settled (settled: unchanged for 25 ms); the screen is redrawn only then,
so drawing never falls inside a bounce being measured. It prints each
press over RTT (values below are placeholders):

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
    queue --> lines["panel_input::lines<br/>changes to edges and levels,<br/>on the trace's own clock"]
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
one entry per millisecond can be appended, whatever the switches do.

**Nothing the contacts do is lost while a page is drawn.** The interrupt
preempts the drawing (the display's writes are processor stores to the
FMC; a pause between two of them is harmless), so every change is in the
queue with the millisecond it happened, whatever the main loop is doing.
The longest the main loop stays away from the queue is one press's work:
the model's slowest press (43.8 ms measured on the board, kit-display
page), the wait for the refresh (at most 16.5 ms) and the slowest page
(20.7 ms): 81 ms, at most 81 entries; the queue holds 512. Should it ever
overflow, the entry is dropped and counted, and the source starts again
from the levels as they are, dropping what it held. An overflow can lose
a press but not invent one: the qualifier takes a press only from a down
edge followed by 20 ms without another, and only if the line still reads
down at the end, which after a restart reads the levels as they are. The
board replay reports the overflow count (must be 0) and the deepest the
queue got (7 of 512 in run 3).

**Cost**: one interrupt per millisecond of three register reads and a
compare, expected under a microsecond each (measured and reported). A
page's bands are written against the panel's refresh with a margin of 78
lines, about 3.8 ms (kit-display page); the interrupt cannot erode it, and
the tear counters already reported per page will show it if it does.

### The trace's clock, not the wall's

Every decision the qualifiers make is a comparison of times: is an edge
older than the arming, has a contact been still for 20 ms, has a held
direction been held for 400 ms. On the Pi those times come from the
kernel's clock, and the time the Pi spends drawing passes on that clock.
On the board, the source the qualifiers read (`panel_input::lines`) keeps
**its own clock, advanced only by the changes and by the qualifiers'
waits**, never by drawing:

- *now* is the source's clock;
- *an edge within a time*: the deadline is *now* plus that time; the
  next change stamped at or before the deadline is returned as its edges
  (one per bit that changed), and *now* moves to its millisecond; if there
  is none, the source waits until the wall clock has passed the deadline
  (by then no change stamped at or before it can still arrive: the
  interrupt stamps each change with the millisecond it reads it), and
  *now* moves to the deadline;
- *pressed* and *released* read the levels at *now*: the last change
  stamped at or before it;
- the settling wait after a screen moves *now* by 100 ms.

So the board decides exactly what the Pi's code decides on the same trace
when drawing takes no time, which is what the host replay computes; the
drawing only delays when a decision is acted on, never which decision it
is. The two conditions are the ones above: the queue does not overflow,
and each change carries the millisecond it happened. This is why the
real-time replay below can be required to equal the host line for line,
milliseconds included.

What that means for a press during a drawing: after a review event the
qualifier arms no earlier than 100 ms (settling) plus 20 ms (all released)
after the event, and the event's work, drawing included, ends within
81 ms of it, so **a review press that begins during a drawing is older
than the arming and is discarded on purpose**, as on the Pi (the Pi's test
`queued_presses_and_controls_held_across_the_screen_are_discarded`). What
the drawing must not lose, and does not: the release of a held up or down
(which stops its repeats), a release and new press inside a repeat
(which breaks the chain), and every PIN move, since the PIN loop has no
settling wait after a count is drawn.

```mermaid
sequenceDiagram
    participant S as switch
    participant T as SysTick interrupt
    participant Q as queue
    participant M as main loop
    participant L as panel
    M->>M: event at t (source clock)
    M->>L: draw page n + 1 (ends before t + 81 ms)
    S->>T: contact closes and bounces during the drawing
    T->>Q: (millisecond, levels) for each change
    M->>M: settling wait: source clock to t + 100 ms
    M->>Q: take changes at or before each deadline
    Note over M: arm once all released for 20 ms after t + 100<br/>the press during the drawing is older: discarded<br/>a later press, still for 20 ms and still down: event
    M->>M: Review::handle(event)
```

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
GPIO numbers; its tests move with it, unchanged but for the line names.
The Pi's `GpioButtons` implements the moved trait, mapping its GPIO
numbers to bits through one table, which also replaces
`joystick_pin::CONTACTS` and `pin_enrollment::BITS`. `GpioButtons::pin_contacts`
and the recovery keyboard it feeds (`recovery_pin`, `token_pin::KeyRepeat`)
keep their own order (`buttons::LINES`, bits 0 to 5) and are not touched.
The board implements the trait as described above. The constants stay the
Pi's, the 100 ms settling wait included: set for the Pi's framebuffer, it
is also what discards a press queued while the screen changed, and a
different value would make the same trace give different events.

**PIN: the Pi's trial, with the key trial's settling rule.**
`PinEntry::sample` is unchanged and shared already. The board's PIN loop
is the Pi trial's (`joystick_pin::enter` and
`verify_practice_sequence`), with its timing: draw the count at 0, wait
100 ms (`SETTLE`), then sample; draw the count after each move; at 9/9
wait 500 ms (`show_pin_count`) before the next prompt. Those waits move
the source's clock, as above. What feeds `PinEntry` differs on the Pi
today: `--panel-trial` asks the kernel to debounce the lines (20 ms) and
polls every 10 ms; the key trial (`pin_enrollment::enter`, which guards
the signing PIN) reads raw levels every 10 ms and passes a reading on only
once it has stood for 20 ms, a chord at once. The board uses the key
trial's rule, moved into `panel-input` as `panel_input::settle` and called
by the key trial from there, and by `--panel-trial` in place of the
kernel's debounce (see [Decisions](#decisions)).

On the board the rule is fed from the source, not polled: at the start of
an entry, the levels at the entry's start; for each change, first the
previous levels at the change's millisecond (a contact down from 200 to
220 has stood 20 ms), then the new levels at the same millisecond; and,
when no change comes before a reading would qualify, the current levels
at the moment it qualifies (20 ms after it began). A position held for
20 ms is therefore seen whatever the main loop was drawing, and the time
of each PIN event is a function of the trace alone.

The Pi polls instead, every 10 ms, so it can miss a position that stands
between 20 and 30 ms. The host replay also runs that polling, through the
same rule, on every PIN trace: on traces whose positions all stand at
least 31 ms, the polled and the fed results must be the same moves, the
same restarts and the same match; the traces with shorter positions are
named in the transcript as the ones where the two may differ, and the
board's result is the fed one.

### Bounce, measured on the board

In `kit-controls-check`'s guided step the main loop does nothing but read
the three input registers in a tight loop, time stamped by the cycle
counter (4 ns), so every edge longer than the loop's period (expected
well under a microsecond; the program prints the measured period) is
recorded. A transition's bounce is the time from its first edge to the
last edge before the line stays unchanged for 25 ms: longer than the 20 ms
settling being validated, so a part that bounces again after a quiet gap
under 20 ms is measured as one long bounce, not split in two; and far
shorter than the second between presses. The program prints, per press,
the edge counts and the bounce of the press and of the release, and per
control the largest of ten. A press that begins during a redraw is marked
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
(`just stm32-kit-demo <name> pin`), it first runs the Pi's practice trial:
nine moves to set, the same nine to repeat, "No match" until they match,
the count drawn after each move as on the Pi ("3/9 moves. …"). The
loops are `panel_input::replay::review_demo` and `practice_trial`, the
same functions the real-time replay runs. The review is still the
transaction the demo is built with (`0a0f9d4c3b15` unless named), decoded
on the board as in issue 72. The automatic two-second walk of issue 72 is
removed from the demo; the walk stays in the report image.

While the review is paged, and never during the PIN, the demo reports its
review text (`REVIEW-TEXT`, one line per line of it), the source's clock
and levels when paging starts (`REVIEW-START`), each change it takes
(`TRACE <ms> <letters>`) and each event and outcome (`EVENT <ms> <event>`);
during the PIN only `PIN <ms> progress <n>`, `restart`, `complete` and
`match`. `cargo run -p panel-input --features replay --example replay_log
-- <log>` replays the recorded changes through `review_demo` on the host
and requires the same events at the same milliseconds (shown failing on a
log with one event a millisecond late).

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
- PIN traces: set, repeat, mismatch, restart with Mode, held directions,
  bounce on every move, a chord whose overlap lasts under 20 ms, and a
  position held exactly 20 ms;
- **traces that need the drawing to lose nothing**, each built so that
  losing what happens during a drawing changes its result: a PIN move
  held 21 ms that begins 1 ms after a move's event (the count is being
  drawn; seen late, it stands under 20 ms and is lost); a chord of 2 ms
  inside a held move, 1 ms after a move's event (unseen, the move counts);
  a held down released and pressed again 1 ms and 3 ms after a repeat's
  event (unseen, the repeats go on). A release seen late is not among
  them: it still stops the repeats, so it would not show a loss. Every
  page is drawn in ten full bands, which takes about 5 ms (the fastest
  transaction's average, 5.25 ms), and the run prints each of these
  pages' drawing time, so it shows the changes fell inside the drawing;
- generated traces: a seeded generator in `panel_input::replay` (presses
  of random length with random bounce, chords, holds past the repeat
  delay, gaps near 20 ms and near the settling wait). The board runs the
  same generator with the same seeds, so the generated traces are
  identical on both sides without a file.

**The replay** (`panel_input::replay`, a `no_std` module under a
feature) feeds a trace's changes to `panel_input::lines` as the queue
would, the qualifiers run unchanged, review events go to `Review::handle`
over the Pi demo's sample review (moved out of `demo.rs` into a JSON file
the Pi demo and both replays include), PIN events to `PinEntry` and the
practice trial. Its transcript is one line per trace: its events with
their milliseconds on the source's clock, the outcome, and a digest
(FNV-1a, 64 bits) of every screen written. The format, with the first
trace's events as the Pi's test fixes them and the other values
placeholders:

```text
REPLAY review a-fresh-bouncing-press-is-accepted-once-after-settling events=Confirm@170,Mode@370 outcome=continue screens=<n> digest=<16 hex>
REPLAY pin set-and-repeat events=progress1@<ms>,…,complete@<ms>,progress1@<ms>,…,complete@<ms> outcome=match screens=<n> digest=<16 hex>
```

```mermaid
flowchart TB
    subgraph host["host, every CI run"]
        traces["trace files<br/>+ seeded generator"] -->|"changes"| hreplay["panel_input::replay<br/>changes given all at once"]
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

1. **The same code, on the M33**: the replay above, the changes given to
   the source all at once. Its transcript must equal the host's, line for
   line. It reports the time each event takes (the model's handling and
   the screen's writing, in cycles) and the stack used (the unused stack
   is painted and the deepest write found, as the report image does).
2. **In real time, with the panel**: the demo's loop itself (the same
   function `kit-demo` runs, the PIN trial included), where the only
   change is that the SysTick interrupt reads the trace's level at the
   current millisecond instead of the three input registers. Changes
   therefore reach the queue only as the wall clock reaches them, while
   pages are drawn, exactly as from fingers. Every page is drawn on the
   panel as in the demo. Because the source's clock is the trace's (see
   [The trace's clock, not the wall's](#the-traces-clock-not-the-walls)),
   the transcript must again equal the host's line for line, milliseconds
   included, on every trace, boundary cases among them. It reports the
   queue's deepest level and the overflow count (must be 0), the slowest
   event with its page, and the stack.

**Can fail, and is shown failing** (recorded before relying on it):

- the host's written traces against their expected events: red against
  the qualifier with its 20 ms settling check removed, against a
  qualifier that accepts a press older than the arming, against a
  settling rule that also makes chords wait 20 ms (the brief-chord trace
  then counts a move), and against one that offers the previous levels a
  millisecond before the change (the 20 ms position is then lost);
- `compare-replay.sh` against a copy of a board report with one event's
  millisecond changed, with one line missing, and with an empty report
  (it must refuse a transcript of zero lines);
- the real-time pass has a built-in control, run every time: the traces
  that need the drawing to lose nothing, replayed once more with the
  SysTick interrupt masked while each page is drawn, so the changes during
  a drawing are lost or stamped late. Each of those traces is built so
  that this changes its result, so the control's transcript must
  **differ** from the host's on every one of them, or the run reports the
  control failed.

## The PIN stays secret on the board

The sequence is never printed, drawn or logged. By construction: the
practice trial draws only the count; the firmware's RTT lines during PIN
entry carry only counts and the match result; the raw-level `TRACE` lines
the demo prints while the review is paged (below) are switched off for
the whole of PIN entry; the sequence stays in `PinEntry`'s zeroised
buffer and is compared with the set one, never copied out. The changes
themselves are PIN material too (which direction went down when): each
queue slot and each change the source holds is overwritten with zeros as
it is consumed, and both are cleared at the end of every PIN entry.

**The test**: two PIN traces with the same timing, the same chords and
the same restarts, but different directions, must produce byte-identical
observable output: every screen written (its digest) and every
transcript and RTT line (trace names and cycle counts left out), on the
host, and on the board through `kit-demo`'s own PIN loop in the
real-time pass. Equal output for different secrets means the output
carries nothing of the secret. It is shown able to fail by two built-in
controls, run every time, whose outputs must differ or the run reports
the control failed: the pair run with a screen function that appends the
last move's letter to the count line, and the pair run with the `TRACE`
lines left on during PIN entry. After the pass the queue's memory is
scanned and must hold no non-zero entry; the scan is shown able to see
residue by running it once on a queue still holding a trace's changes. In
the operator's PIN session the RTT log is checked mechanically for any
`TRACE` line between the PIN's start and its end: there must be none.

## What the operator sees and does

Only after this design is approved. Each step that needs a person is
announced through the parent with its length; no step waits on a prompt
in a terminal.

| Step | The operator does | The operator sees | About |
|---|---|---|---|
| Wiring | wires the six controls and ground as the table and picture say, with the kit unplugged | — | 15 min |
| Wiring check and bounce | plugs the kit in; with nothing pressed, reads the screen; presses each control ten times at about one per second as the header asks | six rows, highlighted once a press settles; the count; any wrong wire named on the screen in red; "Done" and the largest bounce per control | 3 min |
| Paging the review by hand | with the demo flashed, pages its review: down through the rows, right to open entries and read them whole, left back, held up and down to run through a list, Confirm once nothing is left or when the time is up | each press moves one row or opens one entry; nothing skipped or doubled; "Confirmed" at the end | 3 min |
| PIN entry | sets nine moves of their choice (not a real PIN), repeats them wrongly once, then rightly | "0/9 moves" counting up, "No match", then the review | 2 min |

The board's RTT log of the paging session carries `TRACE` lines (the
sampler's changes from the operator's real presses) and `EVENT` lines.
The host replays those recorded changes through the shared code and must
produce the same events at the same milliseconds (`replay_log`): real
switch traces, recorded on the board, replayed to the same results on the
host. The
operator's own report ("each press moved one row") is what only eyes can
add.

## Where the code lives

| Part | Where | What changes |
|---|---|---|
| Press qualifier | `crates/panel-input/src/press.rs`, from `crates/signer-pi/src/buttons.rs` | moved: `EdgeSource` (error type generic), `arm`, `wait_fresh`, `wait_with_repeat`, the constants, the bit-to-event table; tests moved from `buttons/tests.rs` |
| Settling rule | `crates/panel-input/src/settle.rs`, from `key_trial/pin_enrollment.rs` | moved; the key trial and `--panel-trial` call it |
| Changes to edges | `crates/panel-input/src/lines.rs` | new: the queue's entries as an `EdgeSource` and as settled contacts, on the source's own clock, over a small trait the board and the replay implement (take a change, the wall clock's millisecond) |
| Replay | `crates/panel-input/src/replay.rs` (feature `replay`), `tests/replay.rs`, `traces/`, `examples/replay_transcript.rs`, `examples/replay_log.rs` | new: trace parser, seeded generator, the demo's two loops (`review_demo`, `practice_trial`), transcript, the Pi's polling for the PIN comparison; host tests; the host transcript the board is compared with; the replay of a demo's recorded changes |
| Pi | `crates/signer-pi/src/buttons.rs`, `bin/demo/joystick_pin.rs`, `key_trial/pin_enrollment.rs`, `bin/demo.rs` | use the moved code; one GPIO-to-bit table for the qualifier and the two PIN trials; `pin_contacts` and the recovery keyboard unchanged; the sample review to a JSON file |
| Board | `firmware/stm32-decoder/src/controls.rs`, `src/panel.rs`, `src/stack.rs`; `src/bin/kit-controls-check.rs`, `kit-replay.rs`; `kit-demo.rs` | new: pins, SysTick sampler, queue, the board's source; the panel the loops draw on, timing each page and event; the stack painting moved out of the report image into the library; the check and replay images; the demo made interactive (`STM32_KIT_PIN` adds the trial); `scripts/compare-replay.sh`; `scripts/flash-demo.sh` follows the report for `ATTACH_SECONDS` |
| Dependencies | `crates/panel-input/Cargo.toml` | `review-model` (for `ButtonEvent` and, under `replay`, `Review`); no new external crate. The firmware's queue is a fixed array behind the `critical-section` mutex `cortex-m` already provides |
| Recipes | `justfile` | `stm32-controls-check`, `stm32-replay-on-board`, `stm32-kit-demo <name> [pin]` |

## Decisions

| Decision | Chosen | Rejected, and why |
|---|---|---|
| Which controls | external five-way switch and two buttons, as planned | B1 alone (one control cannot page a tree); the touch panel (no Pi equivalent, eyes-on) |
| Which pins | D2 to D7 on CN15, ground on CN13 pin 7 | pins spread over CN13 and CN15 so each has its own edge interrupt line (PB5 and PG5 share line 5): edge interrupts are not used, and one header is simpler to wire; the STMod+ connector (its SPI lines feed the Wi-Fi module, table 14) |
| Pull-ups | internal, active low | external resistors (more wiring for nothing the 40 kΩ internal pull-up lacks at breadboard lengths); series resistors against a firmware fault (the pins are never outputs) |
| Reading | 1 ms sampling interrupt into a queue of changes | an interrupt per edge (a bouncing contact makes bursts of interrupts and needs distinct edge lines); polling from the main loop (stops while a page is drawn: a press can be lost) |
| The qualifiers' clock on the board | the trace's: moved by changes and waits, never by drawing | the wall clock, as on the Pi (drawing time, about 5 to 37 ms a page with the wait for the refresh, would shift every later decision: the same trace would give different events on the board and the host, and a held repeat could be lost) |
| Review qualifier | the Pi's, moved into `panel-input` | a new qualifier for the board (two codes to keep equal, and the traces would test only one) |
| Settling wait on the board | the Pi's 100 ms | a shorter wait now that drawing is synchronous (same traces would give different events; revisit with the front board, on both) |
| PIN settling | the key trial's rule, moved, also used by `--panel-trial`; fed by changes on the board, polled every 10 ms on the Pi | keep the kernel's debounce in `--panel-trial` (two rules on the Pi for one job; the board could match only one of them); poll on the board too (would miss positions standing 20 to 30 ms for no reason). Changes the Pi's trial without a Pi to run it on: the host tests cover the rule, the Pi's GPIO side is unchanged |
| PIN timing | the Pi trial's: 100 ms after each prompt, 500 ms at 9/9 | the key trial's (no waits): the issue names the trial |
| Expected results | produced by the Pi's code on the host | recorded on a Pi (none attached) |
| Secrecy evidence | equal output for different sequences, with two leaking controls | searching the output for the sequence (cannot list every encoding) |

## Test-first order, as it went

1. The trace files, `tests/replay.rs` and the moved press, settling and
   source tests, against stubs: 19 of 27 unit tests and 5 of 8 replay
   tests red, each at an assertion about the missing behaviour (the rest:
   the parser, trace names, and the log control, which need no stub); a
   guard added so the polling comparison cannot pass on nothing.
2. The move (press, settle), the Pi switched to it and its copy deleted,
   `lines` and `replay`: green; the four broken versions above red. One of
   them (chords made to wait) first made the feed spin for ever instead of
   failing: the feed asked the rule again at the same moment when it
   declined; fixed so a declined reading waits for the next change.
3. Planning the board pass found a gap the host could not show: a wait
   past a trace's end ended it before the last changes had been recorded;
   a test added (red without the fix), then the fix.
4. `compare-replay.sh` checked on a synthetic report and ten broken
   copies; `kit-replay` run on the board with its source dropping every
   change (run 1): pass 1 equal, pass 2 different, red. Run 2 green but
   for the drawing control's page times, printed inside its replay line;
   fixed, run 3 green.
5. `kit-controls-check` and the interactive `kit-demo` built.
6. An early review found the real-time pass started a replayed trace from
   the level it had at millisecond 0 while the source started from none:
   a change at 0 was never seen, and the trace that began with one passed
   by luck. A trace whose result depends on it was added (a control down
   from the start holds the arming) and run on the board before the fix:
   pass 2 gave `Open@180` where the host gives `Mode@270` (run 4). Fixed
   (the change at 0 is queued like any other), run 5 green. The same
   review's notes taken in: the demo logs the changes its source already
   holds when paging starts; a press rolled onto a second contact is not
   counted; the script compares every line printed during a PIN entry
   and requires no tearing.
7. The operator sessions wait for the parent's note that the wiring is
   done.

**Board runs so far** (budget 12): 5 (red, green, green after the fix,
red and green for the change at 0);
planned: the wiring check session, the paging and PIN session, the final
demo flash.

## Not verified by this design

- **No Pi**: the traces' expected results come from the Pi's code run on
  the host with drawing taking no time, not from a Pi. On the Pi, drawing
  takes time on the kernel's clock; the 100 ms settling wait was set so
  the screen is up before arming, and whether the Pi's own drawing ever
  shifts a decision is not tested here.
- **The Pi's `--panel-trial` with the moved settling rule** is not run on
  a Pi in this issue.
- **The switch part** is unknown until the operator wires it; its
  terminal names here are the common breakout's, and the wiring check is
  what confirms them.
- **Bounce** is measured on these parts, on this breadboard, at the
  operator's pressing; other parts or a worn switch may bounce longer.
- **The front board's joystick** replaces the breadboard later; its pins
  are another issue's.
