# The review on the STM32 kit's display

Status: design, for review ([issue 72](https://github.com/paolino/air-gap-signer/issues/72)).
The STM32 controller must show the transaction review as the Pi signer
shows it ([front board](https://github.com/paolino/air-gap-signer/blob/main/hardware/front-board/README.md)).
This is the second of five steps: 71 the review model (done,
[One review model](shared-review-model.md)), 72 the kit's display, 73
controls and PIN, 74 confirm and sign, 75 the USB link.

## Who this is for

- **A reviewer of a transaction**, holding the STM32H573I-DK: at power-on
  the kit's 1.54-inch screen shows the first page of a transaction's
  review, with the same characters, colours and marks, at the same
  places, as the Pi's screen shows for that transaction.
- **Whoever checks parity without looking at the glass**: a host test
  says whether the kit's pixels equal the Pi's, page by page; a board run
  reads the display controller's memory back and says whether what
  reached the controller equals the host's rendering, pixel for pixel.
  What only eyes can check (orientation, colour inversion, legibility)
  is named, and left to the operator's look at the board.
- **Whoever writes issues 73 to 75**: the driver takes a screen through
  the model's `Screen` trait and draws it; it knows nothing of the review.

## Results

To be filled with what is built and measured.

## The kit's display

Sources: ST's user manual UM3143 Rev 2
(https://www.st.com/resource/en/user_manual/um3143-discovery-kit-with-stm32h573ii-mcu-stmicroelectronics.pdf),
sections 14.1 and 15.9, tables 26 and 27; ST's board support for this kit,
`stm32h573i_discovery_lcd.c` and `.h`
(https://github.com/STMicroelectronics/stm32h573i-discovery-bsp, commit
`92b219d`), and its controller driver `st7789h2.c`
(https://github.com/STMicroelectronics/stm32-st7789h2, commit `b261566`);
Sitronix's ST7789V datasheet v1.3
(https://newhavendisplay.com/content/datasheets/ST7789V.pdf), sections
7.4.1, 8.8.10, 8.8.11 and 9.1.23. The manual does not name the
controller; ST's board support probes it as an ST7789H2 (it reads register
`0xDA` and expects `0x85`), and the manual's description (240 × 320 × 18
bits of display memory, 262,000 colours) is the ST7789's. A datasheet for
the H2 variant was not found; the ST7789V's interface timing and data
formats are used, and the board's own identification read is checked at
start-up.

| | | Source |
|---|---|---|
| Panel | 1.54-inch TFT, 240 × 240 pixels, white LED backlight, capacitive touch panel (not used) | UM3143 14.1 |
| Controller | ST7789H2, its own display memory (240 × 320 × 18 bits): no framebuffer is needed on the controller's side | UM3143 14.1; ST board support |
| Interface | 8080-style 16-bit parallel bus, driven by the STM32's external memory controller (FMC, bank 1, chip select 1) as a 16-bit SRAM | UM3143 table 26; ST board support `MX_FMC_BANK1_Init` |
| Addresses | command at `0x6000_0000`, data at `0x6000_0002` (FMC address line A0 is the controller's data/command line) | ST board support `LCD_REGISTER_ADDR`, `LCD_DATA_ADDR` |
| Data lines D0–D15 | PD14, PD15, PD0, PD1, PE7–PE15, PD8, PD9, PD10, alternate function 12 | UM3143 table 26; ST board support |
| Control lines | chip select PC7 (alternate function 9), read PD4, write PD5, data/command PF0 (alternate function 12) | same |
| Other lines | reset PH13 (low 1 ms, then 120 ms), panel power PC6 (low turns it on), backlight PI3 (high turns it on), tearing signal PD3 (not used) | UM3143 tables 26 and 27; ST board support `ST7789H2_PowerUp` |

**Initialisation**, ST's sequence (`ST7789H2_Init`, then `DisplayOn`):
sleep in, software reset and 200 ms, sleep out and 120 ms; memory access
order `0x60` (what ST's board support sends for its upright portrait
orientation); pixel format 16 bits (`0x05`); display inversion on;
columns and rows 0 to 239; ST's porch, gate, voltage, frame rate and
gamma values unchanged; tearing signal on; display on. The firmware then
reads the identification register and stops with a message if it is not
`0x85`.

**Bus timing.** ST's board support uses one timing for reads and writes
(address setup 10, data phase 7 cycles of the bus clock). At 250 MHz
(below) the data phase is 28 ns: within the controller's write limits
(write cycle at least 66 ns, each half at least 15 ns) but far below its
limits for reading display memory (read cycle at least 450 ns, read pulse
low at least 355 ns; ST7789V 7.4.1). The driver uses the FMC's separate
read and write timings: writes at 17 bus cycles (68 ns), reads of display
memory at 125 cycles (500 ns).

**Pixels.** Written as RGB 5-6-5, one 16-bit transfer per pixel (ST7789V
8.8.10). Read back, the controller always gives 18 bits per pixel, and
the datasheet asks for the 18-bit format (`0x66`) to be set while reading
(9.1.23): after a dummy read, three 16-bit reads carry two pixels, each
colour in the top six bits of a byte (8.8.11). The driver sets `0x66` to
read and `0x05` back after.

## The clock

The firmware runs today at 64 MHz from the internal oscillator. The
model's slowest press on the largest reviews was 170.9 ms there, over the
100 ms target ([Time per press](shared-review-model.md#time-per-press)),
and drawing a page adds to every press.

**Decision: 250 MHz**, the chip's rated maximum, with the setting the
key-signing firmware already measured on this board: the internal 64 MHz
oscillator through PLL1 (divide by 16, multiply by 125, divide by 2),
voltage scale 0, five flash wait states, instruction cache on; measured
there at 249.7 MHz
([STM32 Cardano key signing](stm32-cardano-key-signing.md)). The firmware
reads the clock registers back and prints them, and the host checks the
frequency from the time stamps of two report lines a known number of
cycles apart, as it does today.

**What changes for the decoder's figures.** Every figure the firmware
reports is in processor cycles; times are cycles divided by the clock.
At 250 MHz the flash needs five wait states instead of the reset setting,
so code that misses the instruction cache costs more cycles: cycle counts
can grow, and times shrink about four times. The decoder's published
figures ([Decoder footprint](stm32-decoder-footprint.md)) stay as
measured, labelled with their 64 MHz clock. The board runs of this ticket
report the decoder's measurements (`MEASURE`) and the model's walks
(`WALK`) again at 250 MHz, and
[Decoder firmware on the STM32H573](stm32-decoder-firmware.md) gives both
clocks' figures side by side.

## What the screen shows

**The same as the Pi, pixel for pixel.** The kit's panel is the Pi's
size (240 × 240), so the kit draws with the Pi's font, at the Pi's size,
in the Pi's colours, at the Pi's positions: what `FbDisplay::show_review`
draws (`crates/signer-pi/src/display.rs`).

| | Pi (`display.rs`, `frame.rs`) | Kit |
|---|---|---|
| Font | DejaVu Sans Mono, 18 px, anti-aliased by `fontdue` 0.9.5 | the same glyphs, rasterised by the same `fontdue` from the same font file, ahead of time |
| Cell | 11 × 21 px (advance, line height) | the same |
| Grid | **21 columns × 11 rows** (header and 10 rows) | the same |
| Header | amber (250, 190, 40) | the same |
| Pending row | red (255, 110, 100) | the same |
| Waived row (not pending) | grey (120, 120, 120) | the same |
| Other rows, and every row of a value's page | near-white (240, 240, 240) on black | the same |
| Selected row | a 4-pixel amber stripe at the right edge, beside the row | the same |
| Colour blending | `blend`: each channel mixed by the glyph's coverage, rounded, packed to RGB 5-6-5 | the same arithmetic |

**The grid is 21 × 11, not 22 × 11.** The model's documents and its board
walks call 22 × 11 the Pi's grid. Run on the Pi's own code,
`TextFont::mono(18.0)` gives an advance of 11 px, glyphs that ink up to
11 px right of their cell and 22 px below its top, so `FbDisplay` fits
(240 − 4 − 11) / 11 + 1 = **21** columns and (240 − 22) / 21 + 1 = 11 rows.
The Pi's flow tests already use (21, 11). So the kit draws at 21 × 11.
The model's equivalence test now compares 21 × 11 too, beside its four
grids: at main's code, 247 reviews, 731,965 presses at 21 × 11 and 32,948
on the synthetic shapes built for 21 columns, every screen, outcome and
count equal to the old review (shown able to fail at this grid: with the
old review one column wider, the first screen differs). This ticket also
moves the board's walks to 21 × 11 and adds 21 × 11 to the host's walk
report beside 22 × 11 (changes in `crates/review-model`'s example and the
firmware; [Where the code lives](#where-the-code-lives) asks for them).

**The marks**, as the model writes them: `selected`, `pending` and
`waived` per row; a pending row is drawn red whether or not it is also
waived, as on the Pi. Every character a row holds is printable ASCII,
`…` or `›` (the `Screen` contract): 97 glyphs.

**Rejected**: an 8 × 16 bitmap font (30 × 15 characters): sharper on a
small panel, but a different grid from the Pi's, so the pages would
differ; and drawing text without anti-aliasing: different pixels from
the Pi's.

## Where the code lives

```mermaid
flowchart LR
    model["review_model::Review<br/>(issue 71)"] -->|"view(&mut Page)"| page["review_display::Page<br/>one screen's characters and marks"]
    page -->|"draw_band(y0, band)"| band["band of 24 pixel rows<br/>11,520 B"]
    band -->|"16-bit writes"| lcd["firmware lcd.rs<br/>FMC + ST7789H2"]
    lcd --> gram[("controller's display memory")]
    gram --> glass["panel"]
    gram -->|"read back"| check["compare with draw_band,<br/>digest"]
```

| Part | Where | What |
|---|---|---|
| The drawing | new crate `crates/review-display`: `no_std`, no `alloc`, no dependencies | `Page`, a `Screen` that keeps one screen: up to 16 rows of up to 32 characters (glyph numbers) and their marks, 530 B; the glyph table; the Pi's colours; `draw_band(&Page, y0, &mut [u16])`, which writes the pixel rows `y0..` of the page into a band as the Pi draws them (background, header, rows in order, then each selected row's stripe), clipped to the band |
| The glyph table | `crates/review-display/src/glyphs.bin` and its metrics, committed | the 97 glyphs' coverage (10,743 B) and placement, from `crates/signer-pi/assets/DejaVuSansMono.ttf` at 18 px by `fontdue`; a test regenerates them with the workspace's `fontdue` (the Pi's) and requires them equal |
| The driver | `firmware/stm32-decoder/src/lcd.rs` | pins, FMC, reset, ST's initialisation, a window of pixel rows, writing a band, reading pixels back; no review, no layout |
| The clock | `firmware/stm32-decoder/src/clock.rs` | 250 MHz, as above |
| Two images | the firmware crate becomes a library and two binaries: today's report (`stm32-decoder`, with the drawing added) and `kit-demo` | see [The demo](#the-demo) |

**No framebuffer.** A page is drawn in ten bands of 24 pixel rows, one
band buffer (11,520 B), each band rendered from the kept screen and
written to the controller, which holds the frame in its own memory. The
screen kept is the model's output for one page, a few hundred bytes, not
pixels. A glyph whose ink crosses a band's edge (descenders reach 22 px
below a row's top, one pixel into the next row) is drawn in both bands,
clipped, in the Pi's order, so each pixel ends as the Pi's last write left
it. A full framebuffer (115,200 B) would fit in the 640 KiB, and was
rejected: it buys nothing the controller's memory does not already hold,
and the comparison below re-renders bands anyway.

**Memory on the board**, besides issue 71's figures: band 11,520 B, the
kept screen 530 B, both static; flash: glyphs 10,743 B, their placement
388 B, the colour tables 2,048 B, and the driver. Measured and reported by
the firmware (`LAYOUT`, stack per draw).

**Rejected**: putting the drawing in the firmware (the host could not run
it, so no host rendering to compare with); making the Pi draw through the
new crate too (one implementation instead of two, but the Pi's font size
is a run-time option from 8 to 60 px, and the review shares the Pi's
`Frame` with messages and the PIN keyboard: the Pi keeps its drawing, and
the parity test below holds the two together); generating the glyphs in
a build script (the firmware has its own lock file, so its `fontdue`
could differ from the Pi's without notice).

**Changes outside the new crate and the firmware**, to approve:

- `crates/signer-pi/src/display.rs`: `show_review`'s drawing moved
  unchanged into a public `draw_review(&mut Frame, &TextFont, &View)`
  that `show_review` calls before writing the frame out, so a test can
  draw a page without a framebuffer device; nothing on the Pi's screen
  changes.
- `crates/review-model/examples/walk_report.rs`: 21 × 11 added to its
  grids, for the board comparison.
- root `Cargo.toml` and `Cargo.lock`: the new workspace member; `fontdue`
  and `signer-pi` as its dev-dependencies.
- `justfile`: recipes to build, test, run on the board and flash the demo.

## How the drawing is verified without eyes

```mermaid
flowchart TB
    subgraph host["host, every CI run"]
        pi["Pi: draw_review<br/>(fontdue at run time)"] -->|"57,600 pixels"| eq1{"equal?"}
        kit["kit: draw_band<br/>(glyph table)"] -->|"57,600 pixels"| eq1
        kit --> hd["digest per input"]
    end
    subgraph board["board run"]
        bk["draw_band + lcd writes"] --> mem[("controller memory")]
        mem -->|"read back, 18 to 16 bits"| eq2{"equal to draw_band?"}
        mem --> bd["digest per input"]
    end
    hd --> eq3{"equal?<br/>compare-draws.sh"}
    bd --> eq3
```

1. **Kit equals Pi, on the host.** For every distinct screen of the walks
   of `review_model::walk` (the board's limits) over the 279 inputs of the
   decoder corpora at 21 × 11, and for a sheet of every glyph in every
   colour, the Pi's `draw_review` and the kit's `draw_band` (the whole
   screen as one band) draw into 240 × 240 RGB 5-6-5 buffers, compared
   pixel for pixel. Shown able to fail first: against the stub that draws
   nothing (the red of test-first), then against a glyph moved one pixel,
   a colour off by one, and a stripe one pixel narrow.
2. **Controller equals host, on the board.** For each screen drawn, the
   firmware reads the 57,600 pixels back from the controller's memory,
   compares each with `draw_band`'s pixel (reduced 18 to 16 bits by
   dropping each colour's lowest bit) and counts mismatches, printing the
   first one's position and both values; it digests the pixels read back
   (BLAKE2b-256, per input). The host prints the digest of the same
   screens from `draw_band`
   (`cargo run -p review-display --example draw_report`), and
   `firmware/stm32-decoder/scripts/compare-draws.sh` compares the two
   reports. Together: what reached the controller equals the host's
   rendering, which equals the Pi's.
3. **The instrument is checked on the board, every run** (`CONTROL` lines):
   all 65,536 RGB 5-6-5 values written and read back, each must come back
   itself after the reduction (so the reduction loses nothing); one page
   compared against an expectation with one pixel changed must report one
   mismatch at that pixel; the previous page compared against the current
   one must report mismatches. The compare script is shown failing on
   copies of a board report with one digest character changed.
4. **What reading back cannot see**, left to the operator's look: the
   memory access order applies to writing and reading alike, so a page
   upside down or mirrored reads back equal; so does a page whose colours
   are inverted on the glass, or a backlight that is off. The operator
   looks at the demo page and says whether it is upright, in the Pi's
   colours and legible.

**Which screens the board draws.** Reading a page back takes at least
86,400 reads of 450 ns, 39 ms, so the board cannot check all 640,709
screens of issue 71's walks (7 hours). Counted on the host at 21 × 11 and
22 × 11 alike: the full walks (every row, page and group of every input)
are 331,578 screens, 315,603 of them in 20 built inputs of the first
image. **Proposed**: every screen of each input's full walk, up to its
first 1,000, drawn, timed and read back: 15,975 screens on the second
image (all of them; the longest full walk there is 809), about 21,700 on
the first (all of the 21 smaller walks, 2,337 screens, and the first
1,000 of each of the 20 larger), about 30 minutes in all with the walks
of issue 71. Every other press of the walks still draws its screen
(timed), without the read back.

**Timed**, per input: the cycles to draw a page (render and write, from
the model's `view` to the last pixel written), slowest and mean, the
press and its drawing together (the latency a reviewer sees, against the
100 ms target), the stack used. Written to the report as `DRAW` lines
beside the `WALK` lines.

## The demo

```mermaid
sequenceDiagram
    participant Power as power on
    participant Fw as kit-demo
    participant Model as review model
    participant Lcd as controller
    Power->>Fw: reset
    Fw->>Fw: clock 250 MHz, lcd init, identity 0x85
    Fw->>Model: decode the demo transaction, Review::new(21 x 11)
    Model->>Fw: view(&mut Page)
    Fw->>Lcd: ten bands
    Fw->>Fw: sleep
```

`kit-demo` decodes one transaction compiled into it, at power-on, and
draws the first page of its review; then it waits. **The transaction**:
`0a0f9d4c3b15`, a mainnet Conway transaction of the decoder's fixtures,
whose first page has a header with a count, a selected row, plain and
pending rows, and both `…` and a cut value; nothing is waived on a first
page. **Choosing another** until issue 73 brings the buttons: name it when
building, `just stm32-kit-demo <name>` (any name of `inputs.txt` or
`inputs-review-corpora.txt`), which builds and flashes the image; the board
shows it at the next reset. The blue button is left to issue 73.

## Test-first order

1. `review-display` with `draw_band` drawing nothing and the glyph table
   empty; the parity test, the glyph regeneration test and the host
   report committed, all failing (recorded).
2. The glyph table and `draw_band`; the tests green; the failing controls.
3. The driver's board check (`CONTROL` and `DRAW` lines, the compare
   script) committed, run on the board failing against the firmware with
   the drawing stubbed (recorded).
4. The driver; the two board images; the demo flashed; `NOTE board shows`.

## Not verified by this design

- That the page is upright, in the right colours and legible on the
  glass: the operator's look.
- The tearing signal is not used: a page is written in about 4 ms against
  a frame of about 17 ms at 60 Hz, so one frame may show the old page's
  bottom under the new page's top; not measured.
- The touch panel is not used.
