# The review on the STM32 kit's display

Status: built and measured, design approved after two reviews ([issue 72](https://github.com/paolino/air-gap-signer/issues/72)).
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
  What only eyes can check is listed, with what the operator looks for
  on the demo page.
- **Whoever writes issues 73 to 75**: the driver takes a screen through
  the model's `Screen` trait and draws it; it knows nothing of the review.

## Results

| | Measured | How |
|---|---|---|
| Same pixels as the Pi | every distinct screen of the board's walks over the 243 reviewed corpus inputs at 21 × 11 (641,038 presses, 165,973 distinct screens) and a sheet of every glyph in every colour: the kit's `draw_band` equals the Pi's `draw_review`, all 57,600 pixels, in bands of 24, 1, 7 and 240 rows | host test, release, about 27 s; seen failing against a band drawing that draws nothing, a glyph moved one pixel, a colour off by one, a stripe one pixel narrow, a band that drops its last row |
| The Pi's grid | 21 × 11, from the Pi's own font code (the model's documents had said 22 × 11); the model's equivalence test now also runs 21 × 11: 731,965 presses there, every screen equal | host tests |
| What reached the controller | 38,038 screens drawn on the board and read back from the controller's memory through its own full window, 0 mismatches, every digest equal to the host's drawing: 22,043 on the first image (`inputs.txt`), 15,995 on the second (`inputs-review-corpora.txt`) | board runs 8 to 11, `compare-draws.sh`; seen failing on a copy with one digest character changed, one with a mismatch, one with a crossing |
| Read-back instrument | every RGB 565 value written and read back equal, at the read timing and at twice its data phase; one changed pixel found where it was changed; a band left out found in exactly its 5,760 pixels | `CONTROL` lines, every run |
| Page changes | every page written as the refresh passes row 239: 0 crossings on all 22,043 pages of the first image (run 10) and all 15,995 of the second (run 11), smallest margin 78 lines on both; before the counter fix below, a few pages of each crossed (runs 8 and 9). A page started at the tearing signal's rise, or 3 ms into the shown rows, crosses (the check can fail) | line counter after each band; `CONTROL` lines |
| The line counter | its readings disagree now and then (2,496 times in the first image's 22,043 pages, pairs such as 192 then 224, 221 then 216): a reading taken while the counter changes. A reading counts only when two consecutive readings agree within a line; on the second image (1,363 disagreements) 2 waits had a single reading saying the refresh had passed row 239 when it had not: each would have started a page early. | [Stray counter readings](#stray-counter-readings) |
| On the glass | the operator, on the cycling demo: "Perfect": the header along the top edge, reading left to right; pages change without a seam; black background | the operator's look, 2026-12-06 |
| Time to draw a page | the 201 committed mainnet transactions (board run 9, 15,721 pages): 5.58 ms on average (1,395,042 cycles: the model's screen, the ten bands rendered and written), each transaction's average between 5.25 and 7.06 ms, the slowest page 8.44 ms (2,110,636 cycles); up to 20.7 ms (5,176,405 cycles, run 10) on the largest built reviews, where the model's screen itself is costly | `DRAW` lines, 250 MHz |
| Latency of a press | at most 47.7 ms (11,917,507 cycles): the press, the wait for the refresh to pass row 239 (up to one frame, 16.5 ms) and the drawing, against the 100 ms target | `DRAW` lines |
| Slowest press of the walks | 43.8 ms (10,943,208 cycles; issue 71: 170.9 ms, 10,937,651 cycles, at 64 MHz) | `WALK` lines |
| Memory added | in RAM, the band 11,520 B and the kept screen 604 B, both static; no heap, 0 allocations; stack at most 6,104 B while drawing and checking; code 141,976 B in all on the measured image, 142,092 B at the final commit (120,508 B before, with the model's walks), glyph coverage 10,743 B, their placement 582 B, the colour tables 2,048 B | `LAYOUT`, `DRAW` lines, `llvm-size` |
| Clock | 250 MHz: 10⁹ cycles between two report lines took 3.94 to 4.01 s by the host's time stamps over runs 6 to 10 | `SPIN` lines |

### Stray counter readings

The first full run of the first image with the page start of
[Orientation](#orientation-and-page-changes-without-tearing) (run 8)
read every screen back equal, and its tearing check counted crossings:
43 bands on 7 of its 19 inputs with 1,000 pages; the second image (run 9)
7 inputs, 4 or 5 bands each. Their margins (−32 to −85 lines) fit a page
started with the refresh inside the shown rows, near row 60, not at
240, while the counter read right after the wait, from which the margins
are computed, agreed with the bands' readings. The likely cause: the
wait took a single counter reading of 240 or more as the refresh passing
row 239.

The counter's readings were then made to agree: two consecutive readings
within a line, or the second following the first through the wrap to 0,
at most five readings. The first image again (run 10): 0 crossings on all
22,043 pages, and 2,496 disagreements caught on the way, the first of
each input printed (192 then 224, 221 then 216, 57 then 56, 1 then 14):
values a reading gives while the counter's bits change. With the fix, no
page of the first image tore. The second image again (run 11), the
firmware now also counting, in the wait for row 240, a single reading
that said the refresh had passed row 239 while the agreed reading said it
had not: 0 crossings on all 15,995 pages, 1,363 disagreements, and 2 such
waits (in `1a2518ef…` and `41c7465d…`), each a page that would have
started early. Before the fix the same image had crossings on 7
inputs (run 9): the stray readings in the wait are measured, and with them
filtered no page tore on either image.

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
7.4.1, 8.8.10, 8.8.11, 9.1.5 to 9.1.8, 9.1.23, 9.1.28 and 9.2.1; ST's
reference manual RM0481 Rev 6
(https://www.st.com/resource/en/reference_manual/rm0481-stm32h52333xx-stm32h56263xx-and-stm32h573xx-armbased-32bit-mcus-stmicroelectronics.pdf),
chapter 23 (the FMC). The manual does not name the controller; ST's board
support probes it as an ST7789H2 (register `0xDA`, a dummy read, then
`0x85`), and the manual's description (240 × 320 × 18 bits of display
memory, 262,000 colours) is the ST7789's. A datasheet for the H2 variant
was not found; the ST7789V's timing and data formats are used, and the
board's identification read is checked at start-up.

| | | Source |
|---|---|---|
| Panel | 1.54-inch TFT, 240 × 240 pixels, white LED backlight, capacitive touch panel (not used) | UM3143 14.1 |
| Controller | ST7789H2, its own display memory (240 × 320 × 18 bits) | UM3143 14.1; ST board support |
| Interface | 8080-style 16-bit parallel bus, driven by the STM32's external memory controller (FMC, bank 1, chip select 1) as a 16-bit SRAM; the FMC runs on the bus clock (HCLK) | UM3143 table 26; ST board support; RM0481 23.4 |
| Addresses | command at `0x6000_0000`, data at `0x6000_0002` (FMC address line A0 is the controller's data/command line) | ST board support `LCD_REGISTER_ADDR`, `LCD_DATA_ADDR` |
| Data lines D0–D15 | PD14, PD15, PD0, PD1, PE7–PE15, PD8, PD9, PD10, alternate function 12 | UM3143 table 26; ST board support |
| Control lines | chip select PC7 (alternate function 9), read PD4, write PD5, data/command PF0 (alternate function 12) | same |
| Other lines | reset PH13 (low 1 ms, then 120 ms), panel power PC6 (low turns it on), backlight PI3 (high turns it on), tearing signal PD3 (an input: see [Orientation](#orientation-and-page-changes-without-tearing)) | UM3143 tables 26 and 27; ST board support `ST7789H2_PowerUp` |

**Initialisation**, ST's sequence (`ST7789H2_Init`, then `DisplayOn`):
sleep in, software reset and 200 ms, sleep out and 120 ms; memory access
order `0x00` (the memory's own order: since the operator's look, see
[Orientation](#orientation-and-page-changes-without-tearing); ST's board
support sends `0x60`, the picture turned 90° clockwise); pixel format `0x55` (16 bits per pixel, the value the datasheet
names; ST sends `0x05`, which differs only in the bits for the unused RGB
interface); display inversion on; columns and rows 0 to 239; ST's porch,
gate, voltage, frame rate and gamma values unchanged; tearing signal on, blanking only (parameter 0);
display on.

**Start-up checks**, printed as `LCD` lines; the firmware stops with a
message if one differs:

| Read | Expected | Meaning |
|---|---|---|
| `0xDA` (dummy read, then the value) | `0x85` | the controller is the ST7789H2 |
| `0x0A`, power mode | `0x9C` | booster on, sleep out, normal mode (not partial), display on, idle off |
| `0x0B`, memory access order | `0x00` | the order sent, RGB order bit 0 |
| `0x0C`, pixel format | `0x05` | 16 bits per pixel on the bus; the controller reads the unused RGB interface's bits back as 0 although `0x55` was written (measured on the board) |
| `0x0D`, image mode | `0x20` | inversion on, vertical scrolling off, gamma curve 1 |

These show the controller accepted the start-up commands; they cannot show
what the panel does with them ([What reading back cannot see](#what-reading-back-cannot-see)).

### Bus timing at 250 MHz

The ST7789V's limits (7.4.1), in 4 ns cycles of the 250 MHz bus clock:
write cycle 66 ns, each write strobe half 15 ns, data and address hold
after a write 10 ns; reading display memory, read cycle 450 ns, read
strobe low 355 ns and high 90 ns between two reads, chip select low at
least 355 ns before the read strobe rises, and the controller may drive
the data lines up to 80 ns after the read strobe rises. ST's board
support uses one timing for both (address setup 10, data phase 7 cycles):
a 28 ns read strobe, far below 355 ns. FMC access mode A cannot space two
reads by 90 ns: its read hold phase is at most 3 cycles and it inserts no
turnaround between two reads.

The driver uses **access mode D**, read and write timings apart
(`FMC_BCR1.EXTMOD` set; reads in `FMC_BTR1`, writes in `FMC_BWTR1`).
In mode D the read strobe is low only in the data phase, after the
address setup and address hold phases, and the turnaround phase
(`BUSTURN` + 1 cycles) follows each transaction on the bank, with the
chip select going high (RM0481 23.4.1, 23.6.4 figures 142 and 143, and
the `FMC_BTRx` description):

| Phase, cycles | Read (`FMC_BTR1`) | Write (`FMC_BWTR1`) |
|---|---:|---:|
| address setup | 15 | 4 |
| address hold | 15 | 2 |
| data | 90 | 7 |
| data hold | 3 | 3 (field value 2) |
| turnaround | 16 (field value 15) | 1 (field value 0) |
| **one transfer** | **139 cycles, 556 ns** | **17 cycles, 68 ns** |

So: read strobe low 360 ns (≥ 355); high between two reads at least
3 + 16 + 15 + 15 = 49 cycles, 196 ns (≥ 90); chip select low to read strobe
rising 480 ns (≥ 355, measured that way in the datasheet's figure 1);
read cycle 556 ns (≥ 450); chip select and address held 12 ns after the strobe rises. Write strobe low 28 ns, high 40 ns, cycle
68 ns, data and address held 12 ns. **After the last read** of a
read-back the driver spins 64 cycles (256 ns, against 80 ns) before its
next write, so the controller has released the data lines whatever the
write's own phases do. Identification and status reads (`0xDA`,
`0x0A`–`0x0D`) use the same read timing, within their own looser limits.

**Bus order.** The default memory map makes `0x6000_0000` normal memory,
where the processor may merge or reorder accesses: a command write and a
data write could reach the bus in one 32-bit transfer. The driver maps
`0x6000_0000`–`0x6000_001F` as an MPU region of device memory (no
gathering, no reordering, no early write acknowledgement) and disables
the FMC's write FIFO (`FMC_BCR1.WFDIS`), so every access reaches the bus
alone, in program order, and a write has completed on the bus before the
next read begins. Every access is a volatile 16-bit access.

**Pixels.** Written as RGB 5-6-5, one transfer per pixel (8.8.10); the
controller stores 6 bits per colour, red and blue with a bit added, green
as written (9.2.1). Read back, it always gives 18 bits per pixel, and the
datasheet asks for the 18-bit format (`0x66`) while reading (9.1.23):
after a dummy read, three transfers carry two pixels, each colour in the
top six bits of a byte (8.8.11). The driver sets `0x66` to read and `0x55`
after. **Back to 16 bits**: red and blue drop their lowest bit, green
keeps all 6, as ST's `ST7789H2_GetPixel` does (masks `0xF800`, `0x07E0`,
`0x001F`).

## The clock

The firmware runs today at 64 MHz from the internal oscillator. The
model's slowest press on the largest reviews was 170.9 ms there, over the
100 ms target ([Time per press](shared-review-model.md#time-per-press)),
and drawing a page adds to every press.

**Decision: 250 MHz**, the chip's rated maximum, with the setting the
key-signing firmware already measured on this board through
`embassy-stm32`: the internal 64 MHz oscillator through PLL1 (divide by
16, multiply by 125, divide by 2), voltage scale 0, five flash wait
states, instruction cache on; measured there at 249.7 MHz
([STM32 Cardano key signing](stm32-cardano-key-signing.md)). This
firmware writes the registers itself, in this order (RM0481 chapters 7,
10 and 11):

1. the internal oscillator undivided (64 MHz) and the instruction cache
   on, as today;
2. voltage scale 0 (`PWR_VOSCR.VOS` = 3), then wait for `PWR_VOSSR.VOSRDY`
   and `ACTVOSRDY`;
3. flash latency 5 and programming delay 2 (`FLASH_ACR.LATENCY` = 5,
   `WRHIGHFREQ` = 2, for 210 to 250 MHz at voltage scale 0, RM0481
   table 48), read back until both read as written;
4. PLL1 from the internal oscillator, divide by 16 (a 4 MHz input,
   `PLL1RGE` = 2), the wide range oscillator (`PLL1VCOSEL` = 0, 500 MHz),
   multiply by 125 (`PLL1N` = 124), divide by 2 (`PLL1P` = 1), output P
   enabled; turn it on and wait for `PLL1RDY`;
5. the system clock from PLL1's P output (`RCC_CFGR1.SW` = 3), wait for
   `SWS` = 3; the bus prescalers stay at 1.

The `CLOCK` line prints `RCC_CR`, `RCC_CFGR1`, `RCC_PLL1CFGR`,
`RCC_PLL1DIVR`, `PWR_VOSSR`, `FLASH_ACR` and `ICACHE_CR` read back. The
cycle constants become times at 250 MHz: the report's final wait
(`drain`) becomes 250,000,000 cycles (one second, as today's 64,000,000
at 64 MHz), and the clock check spins 1,000,000,000 cycles (4 s) between
its two lines, so the host's time stamps give the frequency within about
2.5 %; the clock is a named constant both use.

**What changes for the decoder's figures.** Every figure the firmware
reports is in processor cycles; times are cycles divided by the clock.
At 250 MHz the flash needs five wait states instead of the reset setting,
so code that misses the instruction cache costs more cycles: cycle counts
can grow, and times shrink about four times. The decoder's published
figures ([Decoder footprint](stm32-decoder-footprint.md)) stay as
measured, labelled with their 64 MHz clock. The board runs of this ticket
report the decoder's measurements (`MEASURE`) and the model's walks
(`WALK`) again at 250 MHz, and
[Decoder firmware on the STM32H573](stm32-decoder-firmware.md) and
[One review model](shared-review-model.md#on-the-board) give both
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
walks called 22 × 11 the Pi's grid. Run on the Pi's own code,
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
report beside 22 × 11.

**The marks**, as the model writes them: `selected`, `pending` and
`waived` per row; a pending row is drawn red whether or not it is also
waived, as on the Pi. Every character a row holds is printable ASCII,
`…` or `›` (the `Screen` contract): 97 glyphs. A character outside them
is a broken contract: `Page` counts it, draws nothing for it, and the
firmware reports the count (0 expected).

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
    gram -->|"read back, own window"| check["compare with draw_band,<br/>digest"]
```

| Part | Where | What |
|---|---|---|
| The drawing | new crate `crates/review-display`: `no_std`, no `alloc`, no dependencies | `Page`, a `Screen` that keeps one screen: up to 16 rows of up to 32 characters (glyph numbers) and their marks, 604 B on the board; the glyph table; the Pi's colours; `BAND_ROWS` = 24; `draw_band(&Page, y0, &mut [u16])`, which writes the pixel rows `y0 .. y0 + band.len() / 240` of the page as the Pi draws them (background, header, rows in order, then each selected row's stripe), clipped to the band |
| The glyph table | `crates/review-display/src/glyphs.bin` and `glyphs.rs`, committed | the 97 glyphs' coverage, one byte per pixel, 10,743 B, and per glyph its offset (16 bits), width, height, left bearing and top (8 bits each): 582 B; from `crates/signer-pi/assets/DejaVuSansMono.ttf` at 18 px by `fontdue`; a test regenerates both with the workspace's `fontdue` (the Pi's) and requires them equal |
| The driver | `firmware/stm32-decoder/src/lcd.rs` | pins, FMC, MPU region, reset, initialisation and start-up checks, a window of pixel rows, writing a band, reading a window back; no review, no layout |
| The clock | `firmware/stm32-decoder/src/clock.rs` | 250 MHz, as above |
| Two images | the firmware crate becomes a library and two binaries: today's report (`stm32-decoder`, with the drawing added) and `kit-demo` | see [The demo](#the-demo) |

**No framebuffer.** A page is drawn in ten bands of 24 pixel rows through
one band buffer (11,520 B), each band rendered from the kept screen and
written to the controller, which holds the frame in its own memory. The
screen kept is the model's output for one page, a few hundred bytes, not
pixels. Text rows are 21 pixels apart and ink from 2 to 22 pixels below
a row's top, so every band edge (24, 48, …, 216) cuts through a row of
text: a glyph crossing an edge is drawn in both bands, clipped, in the
Pi's order, so each pixel ends as the Pi's last write left it. A full
framebuffer (115,200 B) would fit in the 640 KiB, and was rejected: it
buys nothing the controller's memory does not already hold, and the
comparison below re-renders bands anyway.

**Memory on the board**, besides issue 71's figures: band 11,520 B, the
kept screen 604 B, both static; flash: glyph coverage 10,743 B, their
placement 582 B, the colour tables 2,048 B, and the driver. Measured and
reported by the firmware (`LAYOUT`, stack per draw).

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
  unchanged into a public `draw_review(&mut Frame, &TextFont, &ReviewColours, &View)`
  that `show_review` calls before writing the frame out, so a test can
  draw a page without a framebuffer device; nothing on the Pi's screen
  changes. Its comment on `open` now says 21 columns (done).
- `crates/signer-pi/src/bin/signer-pi.rs` and `bin/demo.rs`: the `--size`
  help said "18 gives 22 characters per row"; it gives 21 (done).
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
        kit["kit: draw_band, ten bands of 24 rows<br/>(glyph table)"] -->|"57,600 pixels"| eq1
        kit --> hd["digest per input"]
    end
    subgraph board["board run"]
        fill["fill 0..239 with blue"] --> bk["draw_band + lcd writes"]
        bk --> mem[("controller memory")]
        mem -->|"read 0..239 window, 18 to 16 bits"| eq2{"equal to draw_band?"}
        mem --> bd["digest per input"]
    end
    hd --> eq3{"equal?<br/>compare-draws.sh"}
    bd --> eq3
```

1. **Kit equals Pi, on the host.** For every distinct screen of the walks
   of `review_model::walk` (the board's limits) over the 279 inputs of the
   decoder corpora at 21 × 11, and for a sheet of every glyph in every
   colour, the Pi's `draw_review` draws into a 240 × 240 RGB 5-6-5 frame,
   and the kit's `draw_band` draws the same screen **in the firmware's
   bands** (`BAND_ROWS`, ten calls at `y0` = 0, 24, …, 216) assembled into
   a frame; the two are compared pixel for pixel. The same screens are
   also drawn in bands of 1, 7 and 240 rows and must give the same frame,
   so no band height hides a clipping or offset error. Shown able to fail
   first: against the stub that draws nothing (the red of test-first),
   then against a glyph moved one pixel, a colour off by one, a stripe one
   pixel narrow, and a band that drops its last row.
2. **Controller equals host, on the board.** Before each screen it checks,
   the firmware fills the whole window `0..239 × 0..239` with pure blue
   (`0x001F`), a value no page can hold (a host test enumerates every
   pixel value the colour tables, the background and the stripe can
   produce, and requires blue absent); it draws the screen in its bands;
   then it sets the window `0..239 × 0..239` again, independently of the
   bands' write windows, reads the 57,600 pixels back, compares each with
   `draw_band`'s pixel (18 to 16 bits as above) and counts mismatches,
   printing the first one's position and both values; and it digests the
   pixels read back (BLAKE2s-256, per input). A band never written, or
   written to the wrong rows, leaves blue where the page has none. The
   host prints the digest of the same screens drawn by `draw_band` in the
   same 24-row bands (`cargo run -p review-display --example draw_report`),
   and `firmware/stm32-decoder/scripts/compare-draws.sh` compares the two
   reports. Together: what reached the controller equals the host's
   rendering, which equals the Pi's.
3. **The instrument is checked on the board, every run** (`CONTROL` lines):
   all 65,536 RGB 5-6-5 values written and read back, each must come back
   itself (so the reduction to 16 bits loses nothing and the read timing
   samples every line); the same 65,536 values read back once more with
   the read data phase doubled (180 cycles), which must give the same
   values (the timing is not marginal); one page compared against an
   expectation with one pixel changed must report one mismatch at that
   pixel; one page drawn with its last band left out must report
   mismatches (blue) in exactly that band's rows. The compare script is
   shown failing on copies of a board report with one digest character
   changed.

### What reading back cannot see

Reading back observes the controller's memory, which is what the panel
is fed from, through the same window and access order as the writes. It
cannot see what happens between the memory and the glass. Each of these
leaves every check above green:

| Failure | Why read-back misses it | What catches it |
|---|---|---|
| upside down or mirrored (memory access order) | the order applies to reading as to writing | the operator |
| red and blue swapped (`MADCTL` bit 3, or the panel wired BGR) | the swap happens between memory and the panel's drivers (9.1.28) | `0x0B` shows the bit sent; the operator sees the colours |
| a shared 80-row offset (window in rows 80..319 of the 240 × 320 memory) | writes and reads use the same window | the operator: 80 rows of unwritten memory, 80 rows of page missing |
| colours inverted on the glass | inversion is applied after memory | `0x0D` shows inversion on; the operator sees a black background |
| display off, sleep in, partial mode or vertical scrolling | the memory stays readable in each | `0x0A` and `0x0D`; the operator |
| panel power off (`PC6`), backlight off (`PI3`) | the controller's memory is unaffected | the operator |
| gamma or common voltage wrong (washed out, low contrast) | values in memory are right | the operator |
| the panel not refreshed from memory, or a tear while drawing | read-back reads memory, not the panel | the operator |

**The operator's look**, on the demo page (`0a0f9d4c3b15`, first page),
beside the same transaction on the Pi's screen if one is at hand. The page
shows, row by row (printed by
`cargo run -p review-display --example page_text -- interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor`,
from the same `Page` and colour choice the kit draws with):

```text
 0  amber  `REVIEW        33 left`
 1  white  `era: conway`, amber stripe at the right edge
 2  white  `fee: 0.327115 ADA`
 3  red    `valid_until: 2026…74)`
 4  red    `inputs`
 5  red    `  _0: 4ef8149…8e763#4`
 6  red    `  _1: a358f85…d6d12#1`
 7  red    `outputs`
 8  red    `  _0`
 9  red    `  _1`
10  red    `  _2`
```

What to check:

- the header at the very top, in amber, reading left to right, the right
  way up;
- the stripe at the right edge level with `era: conway`;
- the red rows salmon, not blue; the amber amber, not light blue;
- a black background, not white or grey;
- the last row (`_2`) about 1 mm above the bottom edge, with nothing but
  black below it and no band of noise anywhere;
- bright, sharp text, the contrast of the Pi's screen.

**Which screens the board draws.** Reading a page back takes 86,401 reads
of 556 ns, 48 ms; filling and drawing about 8 ms more; digesting the
115,200 bytes read about 9 ms. So the board cannot draw and check all
640,672 screens of the walks at 21 × 11 (about 10 hours). Counted on the
host at 21 × 11: the full walks (every row, page and group of every
input) are 331,630 screens, 315,635 in the first image, whose 19 largest
walks exceed 1,000 screens each. **Decision**: every screen of each
input's full walk, up to its first 1,000, is filled, drawn, timed and
read back: 22,043 screens on the first image (all of its 22 walks of at
most 1,000, 3,043 screens, and the first 1,000 of the 19 others) and
15,995 on the second (all of them; the longest full walk there is 813):
38,038 screens. Measured: the first image's run took 43 minutes, the
second's 28, issue 71's walks included (about 115 ms a checked screen:
the fill, the wait for the refresh, the page, the read-back and the
digest). The other presses of the walks run as issue 71's walks do,
their screens digested as text, not drawn. Both runs have a 60-minute
limit (`BOARD_TIMEOUT`, default 3600).

**Timed**, per input over the drawn screens: the cycles to draw a page
(render and write, from the model's `view` to the last pixel written),
slowest and mean; the press and its drawing together (the latency a
reviewer sees, against the 100 ms target); the stack used. Issue 71's
slowest press over all presses is reported too, so the worst latency is
bounded by the slowest press plus the slowest draw. Written as `DRAW`
lines beside the `WALK` lines.

## The demo

```mermaid
sequenceDiagram
    participant Power as power on
    participant Fw as kit-demo
    participant Model as review model
    participant Lcd as controller
    Power->>Fw: reset
    Fw->>Fw: clock 250 MHz, lcd init, start-up checks
    Fw->>Model: decode the demo transaction, Review::new(21 x 11)
    loop each event from the kit's controls (issue 73)
        Fw->>Model: Review::handle(event)
        Model->>Fw: view(&mut Page)
        Fw->>Lcd: once the refresh passes row 239, ten bands
    end
```

`kit-demo` decodes one transaction compiled into it, at power-on, and
shows its review (see
[Orientation](#orientation-and-page-changes-without-tearing)), no check
fill. Until issue 73 it walked the review by itself, one press every two
seconds; since issue 73 it is paged with the kit's controls
([The controls and the PIN on the STM32 kit](kit-controls.md)). **The transaction**:
`0a0f9d4c3b15`, a mainnet Conway transaction of the decoder's fixtures,
whose first page has a header with a count, a selected row, plain and
pending rows, and both `…` and a cut value; nothing is waived on a first
page. **Choosing another**: name it when building, `just stm32-kit-demo <name>`
(any name of `inputs.txt` or `inputs-review-corpora.txt`), which builds
and flashes the image; the board shows it at the next reset. The blue
button B1 is not used (see the controls page).

## Orientation, and page changes without tearing

Design change, after the operator watched the first full board run
(2026-12-06). What the glass showed: the text reads correctly and is not
mirrored; amber header, red pending rows and the amber stripe as listed
above; a black background; no offset band; the backlight on. Two things
to change: **the picture must turn 90° counterclockwise** (the operator,
facing the screen; under `0x60` the top of the text pointed at the
board's Ethernet-socket edge), and at every change of page the sentinel
blue and the new page met along a **diagonal** edge.

**The turn: memory access order `0x00`** (`MY` = 0, `MX` = 0, `MV` = 0,
`ML` = 0, RGB order). The ST7789V's figure 33 (8.12) shows where each
order puts the host's image in display memory: under `0x60` (`MV` = 1,
`MX` = 1) the host's first row goes down the memory's right-hand column,
the host's top-left corner to the memory's top-right: the memory's own
picture turned 90° clockwise. Turning that 90° counterclockwise gives the
memory's own order, `0x00`: the host's row `y` is memory row `y`, its
column `x` memory column `x`. Rows 0 to 239 of the 240 × 320 memory, as
ST's board support uses for `0x00`.

**Why the seam was diagonal.** The panel refreshes its memory a row at a
time, in memory row order (9.1.28, `ML` = 0: top to bottom). Under `0x60`
a page written row by row of the image was written column by column of
the memory, so the write swept across the rows the refresh swept down,
and the two met on a diagonal. Under `0x00` the write runs down the memory
rows in the refresh's own direction; what is left is timing.

**The refresh, measured.** The panel's line counter (`GSCAN`, `0x45`: a
dummy read, then the counter's high and low bytes; 9.1.36) counts from
the first line of vertical sync and wraps through 0 inside blanking. The
tearing signal on PD3 (a digital input; `TEON` parameter 0, blanking only,
8.15.1) rises at the end of the last active line and falls at the first,
row 0. Sync is not set by the porch register (`PORCTRL` sets only the back
and front porches, 9.2.3), so nothing is computed from settings: at
start-up the firmware measures over a full frame `te_rise` and `te_fall`
(the counter when the signal rises, low then high, and when it falls),
`total_lines` (the largest counter value over the frame, plus one) and
`frame_cycles` (rise to rise). It stops with a message unless the signal
rose and fell within two frames' time, `te_rise` differs from `te_fall`,
`total_lines` is at least 320 (the controller's gate lines) and the frame
lasts 15 to 20 ms. On the board: `te_rise` 333, `te_fall` 1, 334 lines,
4,133,268 cycles a frame (16.5 ms, 49.5 µs a line).

**When a page is written.** The signal is high for only 2 lines, so a
write started at its rise reaches row 0 too late: band 0 takes about
0.6 ms, 12 lines. What gives room is the rest of the controller's 320
gate lines: memory rows 240 to 319 are scanned but not shown on this
240-row panel. The refresh's row is `row = (line − te_fall) mod
total_lines` (row 0 at the fall; 240 and up are unshown rows, then the
porches). **A page's write starts as the refresh passes row 239**: the
firmware reads the counter until `row` goes from below 240 to 240 or
more, each phase bounded by two frames' time (on expiry the page is
written untimed and counted, `no_signal`). From row 240 the refresh needs
94 lines (334 − 240), 4.65 ms, to come round to row 0, while a band takes
0.55 to 0.79 ms against the refresh's 1.19 ms for 24 rows: the write
starts ahead and pulls away.

```mermaid
sequenceDiagram
    participant Fw as firmware
    participant Lcd as controller
    participant Scan as panel refresh
    Fw->>Fw: view(&mut Page)
    loop until the row passes 239
        Fw->>Lcd: read the line counter
    end
    loop ten bands of 24 rows
        Fw->>Lcd: draw_band, window, write
        Fw->>Lcd: read the line counter: the band's margin
    end
    Note over Scan: reaches row 0 after the shown rows were written
```

**The tear-free condition, for any start**
(`review_display::refresh::band_margin`, tested on the host over the
measured panel): from the row `row0` the refresh is on when the write
starts, it next reaches band `k` (rows `24k` to `24k + 23`) after `d =
(24k − row0) mod total_lines` lines, or at once if `row0` is inside the
band. After band `k` is written the firmware reads the row again: `passed
= (row − row0) mod total_lines` lines have gone by, counted only within
three quarters of a frame's cycles of the start (12.4 ms), so no lap of
the counter can alias; past that it is a crossing. The guard times the
bands only, from the start of the write: the model's screen is computed
before it (a whole page, screen included, took at most 7.93 ms on the
smoke run and 8.44 ms on the mainnet transactions; the 20.7 ms of the
largest built reviews is their screen, outside the guard). Band `k` is tear-free if `passed < d`, with a margin of
`d − passed` lines. From row 240, band 0 has `d` = 94 lines against about
12 passed.

**The check shown able to fail.** On the host, the rule over the measured
panel: starts at rows 240 to 245 never cross, a start at the signal's
rise (row 332, `d` = 2 for band 0) and one 3 ms into the shown rows (row
61: the refresh reaches band 3 after 11 lines, while bands 0 to 3 take
about 48) do; the test fails against a rule that never reports a tear
and against one that misses a start inside a band. On the board, every
run (`CONTROL` lines): a page written past row 239 (`after-row-239`) must
not cross, one written at the rise (`at-rise`) and one 3 ms after the fall
(`late`) must. The checking image reports per input the crossings (0
expected), the smallest margin and the longest wait (`DRAW` lines);
`compare-draws.sh` checks the three controls and 0 crossings on the
pages of the walks, and fails on a copy of a report with one crossing.

**What else changes**: the expected `0x0B` is `0x00`; reading back keeps
its own full window `0..239 × 0..239`, in the same order as the writes,
and the host rendering and digests are unchanged (the image's rows and
columns are the same; only where the controller puts them differs). The
memory access order is invisible to reading back, as before: the operator
checks the turn by eye. The check fill stays in the checking image only:
the blue there is the check, flashing by design. The demo and the product
never fill. Waiting for the refresh adds up to one frame, 16.5 ms, to a
press, reported in the press with its drawing.

**The demo** draws without the fill and, until issue 73's buttons, walks
the demo transaction by itself: the full walk of `review_model::walk`
(every row, page and group, accepting and undoing), one press every two
seconds, over and over, printing each page's margins. The operator judges
the turn and the page changes by eye on it.

**Not verified by this change**: that the panel shows memory row 0 when
the counter says so. The counter and the signal are the controller's; the
glass is the operator's look at the cycling demo.

## Test-first order

1. `review-display` with `draw_band` drawing nothing and the glyph table
   empty; the parity test, the glyph regeneration test, the band-height
   test, the blue-is-unreachable test and the host report committed, all
   failing (recorded).
2. The glyph table and `draw_band`; the tests green; the failing controls.
3. The driver's board check (`LCD`, `CONTROL` and `DRAW` lines, the
   compare script) committed, run on the board failing against the
   firmware with the drawing stubbed (recorded).
4. The driver; the two board images; the demo flashed; `NOTE board shows`.

## Not verified by this design

- Everything in [What reading back cannot see](#what-reading-back-cannot-see)
  but the start-up registers: orientation and mirroring, red and blue
  order on the panel, a shared window offset, inversion on the glass,
  display off, sleep, partial mode or scrolling as the panel shows them,
  panel power, backlight, gamma and common voltage, refresh: the
  operator's look at the demo page, once.
- That every crossing of runs 8 and 9 came from a stray reading in the
  wait: stray readings that would have started a page early are measured
  (2 on run 11, against crossings on 7 inputs on run 9: random events,
  counts of the same order), and with them filtered no page tore on either
  image; a one-to-one match was not made.
- The page changes on the glass were judged by the operator on the
  cycling demo, once: "Perfect".
- On the board, the full walks of the 19 largest inputs are drawn and
  read back up to their first 1,000 screens; the other presses' screens
  are not drawn. The host's parity test covers every distinct screen.
- The touch panel is not used.
