//! The STM32H573I-DK's 1.54-inch 240 × 240 display: an ST7789H2 on an
//! 8080-style 16-bit bus driven by the FMC (bank 1, chip select 1).
//!
//! Pins and lines: ST's user manual UM3143, tables 26 and 27, and its board
//! support `stm32h573i_discovery_lcd.c`. The controller's commands,
//! initialisation and read formats: ST's `st7789h2.c` and Sitronix's
//! ST7789V datasheet. A driver only: it writes and reads pixels; what the
//! pixels are is `review_display`'s.

use crate::{delay_ms, modify32, read32, spin, write32};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Commands at A0 low, data at A0 high (`HADDR[1]` drives A0 on a 16-bit
/// bank).
const COMMAND: *mut u16 = 0x6000_0000 as *mut u16;
const DATA: *mut u16 = 0x6000_0002 as *mut u16;

const RCC_AHB2ENR: usize = 0x4402_0c8c;
const RCC_AHB4ENR: usize = 0x4402_0c94;
const FMC_BCR1: usize = 0x4700_0400;
pub const FMC_BTR1: usize = 0x4700_0404;
const FMC_BWTR1: usize = 0x4700_0504;

const GPIOC: usize = 0x4202_0800;
const GPIOD: usize = 0x4202_0c00;
const GPIOE: usize = 0x4202_1000;
const GPIOF: usize = 0x4202_1400;
const GPIOH: usize = 0x4202_1c00;
const GPIOI: usize = 0x4202_2000;

pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 240;

/// Reads, mode D: address setup 15, address hold 15, data 90 cycles
/// (360 ns read strobe low, at least 355), data hold 3, turnaround 16
/// (field 15): at 250 MHz a read is 139 cycles, 556 ns (at least 450),
/// and the read strobe stays high at least 46 cycles, 184 ns, between two
/// reads (at least 90).
pub const READ_TIMING: u32 =
    (3 << 30) | (3 << 28) | (0xff << 20) | (15 << 16) | (90 << 8) | (15 << 4) | 15;

/// The same with the data phase doubled (180 cycles): the read-back control.
pub const SLOW_READ_TIMING: u32 = (READ_TIMING & !(0xff << 8)) | (180 << 8);

/// Writes, mode D: address setup 4, address hold 2, data 7 cycles (write
/// strobe low 28 ns), data hold 3 (field 2, 12 ns, at least 10),
/// turnaround 1: 17 cycles, 68 ns a write (at least 66).
const WRITE_TIMING: u32 = (2 << 30) | (3 << 28) | (0xff << 20) | (7 << 8) | (2 << 4) | 4;

/// What the controller says about itself after start-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    /// `0xDA`: `0x85` for the ST7789H2.
    pub id: u8,
    /// `0x0A`: booster on, sleep out, normal mode, display on: `0x9C`.
    pub power: u8,
    /// `0x0B`: the memory access order sent, `0x00`.
    pub access: u8,
    /// `0x0C`: 16 bits per pixel on the bus, `0x05`: the controller reads
    /// the unused RGB interface's bits as 0 although `0x55` was written
    /// (measured on the board).
    pub format: u8,
    /// `0x0D`: inversion on, no scrolling, gamma curve 1: `0x20`.
    pub image: u8,
}

impl Status {
    pub const EXPECTED: Status = Status {
        id: 0x85,
        power: 0x9c,
        access: 0x00,
        format: 0x05,
        image: 0x20,
    };
}

/// A pin as FMC alternate function `af`, very high speed.
fn alternate(port: usize, pin: usize, af: u32, pull_up: bool) {
    modify32(port, 0b11 << (2 * pin), 0b10 << (2 * pin));
    modify32(port + 0x08, 0b11 << (2 * pin), 0b11 << (2 * pin));
    modify32(
        port + 0x0c,
        0b11 << (2 * pin),
        u32::from(pull_up) << (2 * pin),
    );
    let (afr, shift) = (port + 0x20 + 4 * (pin / 8), 4 * (pin % 8));
    modify32(afr, 0xf << shift, af << shift);
}

/// A pin as a push-pull output, set to `high`.
fn output(port: usize, pin: usize, high: bool) {
    set(port, pin, high);
    modify32(port + 0x08, 0b11 << (2 * pin), 0b11 << (2 * pin));
    modify32(port, 0b11 << (2 * pin), 0b01 << (2 * pin));
}

fn set(port: usize, pin: usize, high: bool) {
    write32(port + 0x18, 1 << (pin + if high { 0 } else { 16 }));
}

fn command(c: u8) {
    unsafe { core::ptr::write_volatile(COMMAND, u16::from(c)) }
}

fn data(d: u16) {
    unsafe { core::ptr::write_volatile(DATA, d) }
}

fn read() -> u16 {
    unsafe { core::ptr::read_volatile(DATA) }
}

fn command_with(c: u8, params: &[u8]) {
    command(c);
    for &p in params {
        data(u16::from(p));
    }
}

/// A one-byte register: the command, a dummy read, the value.
fn read_register(c: u8) -> u8 {
    command(c);
    let _ = read();
    let v = read() as u8;
    after_reads();
    v
}

/// The controller may drive the data lines up to 80 ns after the read
/// strobe rises: 256 ns before the next write.
fn after_reads() {
    cortex_m::asm::dsb();
    spin(64);
}

/// The FMC's bank 1 addresses as device memory: no gathering, no
/// reordering, so a command and its data reach the bus as two transfers,
/// in order. MPU region 0; the default map stays for everything else.
fn device_region() {
    const MPU_CTRL: usize = 0xe000_ed94;
    const MPU_RNR: usize = 0xe000_ed98;
    const MPU_RBAR: usize = 0xe000_ed9c;
    const MPU_RLAR: usize = 0xe000_eda0;
    const MPU_MAIR0: usize = 0xe000_edc0;
    cortex_m::asm::dsb();
    write32(MPU_CTRL, 0);
    // Attribute 0: device, non-gathering, non-reordering, no early
    // write acknowledgement.
    modify32(MPU_MAIR0, 0xff, 0x00);
    write32(MPU_RNR, 0);
    // Base, not shareable, read-write at any privilege, never executed.
    write32(MPU_RBAR, 0x6000_0000 | (0b01 << 1) | 1);
    // Limit 0x6000_001F, attribute 0, enabled.
    write32(MPU_RLAR, 0x6000_0000 | 1);
    // Enabled, with the default map for every other address.
    write32(MPU_CTRL, 1 | (1 << 2));
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}

/// Power, bus and controller up, as ST's board support and `ST7789H2_Init`
/// do; then the start-up registers read back.
pub fn init() -> Status {
    // GPIO C, D, E, F, H, I and the FMC clocked.
    modify32(RCC_AHB2ENR, 0x1bc, 0x1bc);
    modify32(RCC_AHB4ENR, 1 << 16, 1 << 16);
    let _ = read32(RCC_AHB4ENR);

    // Chip select PC7 (AF9, pulled up as ST does); read PD4, write PD5,
    // A0 PF0 and the data lines (AF12).
    alternate(GPIOC, 7, 9, true);
    for pin in [0, 1, 4, 5, 8, 9, 10, 14, 15] {
        alternate(GPIOD, pin, 12, false);
    }
    for pin in 7..=15 {
        alternate(GPIOE, pin, 12, false);
    }
    alternate(GPIOF, 0, 12, false);
    // The tearing signal, PD3, an input.
    modify32(GPIOD, 0b11 << 6, 0);

    device_region();
    write32(FMC_BTR1, READ_TIMING);
    write32(FMC_BWTR1, WRITE_TIMING);
    // Bank on, SRAM, 16 bits, writes allowed, extended mode (separate
    // write timing), write FIFO off, controller on.
    modify32(
        FMC_BCR1,
        (1 << 31)
            | (1 << 21)
            | (1 << 14)
            | (1 << 13)
            | (1 << 12)
            | (1 << 6)
            | (0b11 << 4)
            | (0b11 << 2)
            | (1 << 1)
            | 1,
        (1 << 31) | (1 << 21) | (1 << 14) | (1 << 12) | (0b01 << 4) | 1,
    );

    // Panel power on (PC6 low), reset (PH13) low 1 ms then 120 ms, then
    // the backlight (PI3 high).
    output(GPIOC, 6, false);
    output(GPIOH, 13, false);
    delay_ms(1);
    set(GPIOH, 13, true);
    delay_ms(120);
    output(GPIOI, 3, true);

    command(0x10); // sleep in
    delay_ms(10);
    command(0x01); // software reset
    delay_ms(200);
    command(0x11); // sleep out
    delay_ms(120);
    // The memory's own order: the host's rows are memory rows, which the
    // panel refreshes in turn (ST7789V figure 33; ST sends 0x60, the
    // picture turned 90° clockwise).
    command_with(0x36, &[0x00]);
    command_with(0x3a, &[0x55]); // 16 bits per pixel
    command(0x21); // inversion on
    command_with(0x2a, &[0, 0, 0, 239]);
    command_with(0x2b, &[0, 0, 0, 239]);
    command_with(0xb2, &[0x0c, 0x0c, 0x00, 0x33, 0x33]); // porch
    command_with(0xb7, &[0x35]); // gate
    command_with(0xbb, &[0x1f]); // common voltage
    command_with(0xc0, &[0x2c]);
    command_with(0xc2, &[0x01, 0xc3]);
    command_with(0xc4, &[0x20]);
    command_with(0xc6, &[0x0f]); // frame rate
    command_with(0xd0, &[0xa4, 0xa1]); // power
    command_with(
        0xe0,
        &[
            0xd0, 0x08, 0x11, 0x08, 0x0c, 0x15, 0x39, 0x33, 0x50, 0x36, 0x13, 0x14, 0x29, 0x2d,
        ],
    );
    command_with(
        0xe1,
        &[
            0xd0, 0x08, 0x10, 0x08, 0x06, 0x06, 0x39, 0x44, 0x51, 0x0b, 0x16, 0x14, 0x2f, 0x31,
        ],
    );
    command_with(0x35, &[0x00]); // tearing signal on, blanking only
    command(0x29); // display on
    command(0x11); // sleep out, as ST's DisplayOn
    delay_ms(10);

    Status {
        id: read_register(0xda),
        power: read_register(0x0a),
        access: read_register(0x0b),
        format: read_register(0x0c),
        image: read_register(0x0d),
    }
}

/// Columns `x0..=x1` and rows `y0..=y1` as the window the next memory
/// write or read walks.
fn window(x0: u16, x1: u16, y0: u16, y1: u16) {
    let b = |v: u16| [(v >> 8) as u8, v as u8];
    let (a, c) = (b(x0), b(x1));
    command_with(0x2a, &[a[0], a[1], c[0], c[1]]);
    let (a, c) = (b(y0), b(y1));
    command_with(0x2b, &[a[0], a[1], c[0], c[1]]);
}

/// Pixel rows `y0..` of the whole width: as many rows as `pixels` holds.
pub fn write_rows(y0: usize, pixels: &[u16]) {
    let rows = pixels.len() / WIDTH;
    if rows == 0 {
        return;
    }
    window(0, WIDTH as u16 - 1, y0 as u16, (y0 + rows - 1) as u16);
    command(0x2c);
    for &p in &pixels[..rows * WIDTH] {
        data(p);
    }
}

/// Every pixel the same colour.
pub fn fill(colour: u16) {
    window(0, WIDTH as u16 - 1, 0, HEIGHT as u16 - 1);
    command(0x2c);
    for _ in 0..WIDTH * HEIGHT {
        data(colour);
    }
}

/// `n` pixels from the top-left corner, row by row, each `f(i)`.
pub fn write_with(n: usize, f: impl Fn(usize) -> u16) {
    window(0, WIDTH as u16 - 1, 0, HEIGHT as u16 - 1);
    command(0x2c);
    for i in 0..n {
        data(f(i));
    }
}

/// 6-bit red, green and blue back to RGB 565: red and blue drop their
/// lowest bit, green keeps all six.
fn rgb565(r6: u16, g6: u16, b6: u16) -> u16 {
    ((r6 >> 1) << 11) | (g6 << 5) | (b6 >> 1)
}

/// Read the whole panel's memory back through its own window, row by row:
/// `f(index, pixel)` for each of the 57,600 pixels. The controller gives
/// 18 bits per pixel, two pixels in three transfers, each colour in the
/// top six bits of a byte (ST7789V 8.8.11), with the 18-bit format set
/// while reading (9.1.23).
pub fn read_frame(mut f: impl FnMut(usize, u16)) {
    window(0, WIDTH as u16 - 1, 0, HEIGHT as u16 - 1);
    command_with(0x3a, &[0x66]);
    command(0x2e);
    let _ = read();
    let hi = |w: u16| (w >> 10) & 0x3f;
    let lo = |w: u16| (w >> 2) & 0x3f;
    let mut i = 0;
    while i < WIDTH * HEIGHT {
        let (a, b, c) = (read(), read(), read());
        f(i, rgb565(hi(a), lo(a), hi(b)));
        f(i + 1, rgb565(lo(b), hi(c), lo(c)));
        i += 2;
    }
    after_reads();
    command_with(0x3a, &[0x55]);
}

/// The tearing signal, PD3: high while the panel is in vertical blanking
/// (`TEON` parameter 0).
pub fn blanking() -> bool {
    read32(GPIOD + 0x10) & (1 << 3) != 0
}

/// Wait until the tearing signal goes to `level` from the other level;
/// `false` if it did not within `limit` cycles.
fn wait_level(level: bool, limit: u32) -> bool {
    let start = cortex_m::peripheral::DWT::cycle_count();
    let mut other = false;
    loop {
        let b = blanking();
        if b != level {
            other = true;
        } else if other {
            return true;
        }
        if cortex_m::peripheral::DWT::cycle_count().wrapping_sub(start) > limit {
            return false;
        }
    }
}

/// The line the panel refreshes now, counted from the first line of
/// vertical sync (`GSCAN`, ST7789V 9.1.36).
pub fn scan_line() -> u16 {
    command(0x45);
    let _ = read();
    let hi = read() as u8;
    let lo = read() as u8;
    after_reads();
    u16::from_be_bytes([hi, lo])
}

/// Line counter readings that disagreed with the next reading by more
/// than a line, since [`reset_glitches`]; and the first such pair, packed
/// as `first << 16 | next`.
pub static GLITCHES: AtomicU32 = AtomicU32::new(0);
pub static FIRST_GLITCH: AtomicU32 = AtomicU32::new(0);

/// Waits for row 240 in which a single reading said the refresh had passed
/// row 239 while the agreed reading said it had not: each would have
/// started a page early, inside the shown rows.
pub static EARLY_STARTS: AtomicU32 = AtomicU32::new(0);

pub fn reset_glitches() {
    GLITCHES.store(0, Relaxed);
    EARLY_STARTS.store(0, Relaxed);
    FIRST_GLITCH.store(0, Relaxed);
}

/// The line counter, read until two consecutive readings agree within a
/// line (or the second follows the first through the wrap to 0), at most
/// five readings; every disagreement counted in [`GLITCHES`].
pub fn scan_line_agreed() -> u16 {
    let mut a = scan_line();
    for _ in 0..4 {
        let b = scan_line();
        if b.wrapping_sub(a) <= 1 || (b <= 1 && a >= 300) {
            return b;
        }
        if GLITCHES.fetch_add(1, Relaxed) == 0 {
            FIRST_GLITCH.store(u32::from(a) << 16 | u32::from(b), Relaxed);
        }
        a = b;
    }
    a
}

/// The panel's refresh, measured at start-up from the hardware (the line
/// counter wraps through 0 inside blanking, at vertical sync).
#[derive(Debug, Clone, Copy)]
pub struct Refresh {
    /// The line counter when the tearing signal rises: the last active
    /// line ended, the front porch starts.
    pub te_rise: u16,
    /// The line counter when it falls: row 0 is refreshed.
    pub te_fall: u16,
    /// The largest counter value over a frame, plus one.
    pub total_lines: u16,
    /// Lines from the rise to row 0.
    pub blank: u16,
    /// Cycles from one rise to the next.
    pub frame_cycles: u32,
}

impl Refresh {
    /// The memory row the refresh is on, from a counter value: row 0 at the
    /// signal's fall; rows 240 and up are not shown, then come the porches.
    pub fn row(&self, line: u16) -> u16 {
        let t = u32::from(self.total_lines);
        ((u32::from(line) + t - u32::from(self.te_fall) % t) % t) as u16
    }
}

/// Wait until the refresh passes the last shown row, 239: the counter's
/// row goes from below 240 to 240 or more. The cycles waited, or `None`
/// within two frames.
pub fn wait_past_shown_rows(refresh: &Refresh) -> Option<u32> {
    use cortex_m::peripheral::DWT;
    let start = DWT::cycle_count();
    let mut below = false;
    loop {
        // A single reading, as the wait took it before readings had to agree.
        let single = refresh.row(scan_line()) < 240;
        let shown = refresh.row(scan_line_agreed()) < 240;
        if below && shown && !single {
            EARLY_STARTS.fetch_add(1, Relaxed);
        }
        if shown {
            below = true;
        } else if below {
            return Some(DWT::cycle_count().wrapping_sub(start));
        }
        if DWT::cycle_count().wrapping_sub(start) > TWO_FRAMES {
            return None;
        }
    }
}

/// Two frames at 60 Hz, in cycles: the longest a wait for the tearing
/// signal may take.
const TWO_FRAMES: u32 = crate::clock::HZ / 30;

/// Measure the refresh over a full frame. Refused, with the reason, unless
/// the tearing signal rises and falls within two frames' time, the line
/// counter moves (the counter at the rise differs from the one at the
/// fall, and it reaches at least 320 lines, the controller's gate lines),
/// and the frame lasts 15 to 20 ms.
pub fn calibrate() -> Result<Refresh, &'static str> {
    use cortex_m::peripheral::DWT;
    if !wait_level(true, TWO_FRAMES) {
        return Err("the tearing signal did not rise");
    }
    let rise = DWT::cycle_count();
    let te_rise = scan_line_agreed();
    let mut largest = te_rise;
    while blanking() {
        largest = largest.max(scan_line_agreed());
        if DWT::cycle_count().wrapping_sub(rise) > TWO_FRAMES {
            return Err("the tearing signal did not fall");
        }
    }
    let te_fall = scan_line_agreed();
    while !blanking() {
        largest = largest.max(scan_line_agreed());
        if DWT::cycle_count().wrapping_sub(rise) > TWO_FRAMES {
            return Err("the tearing signal did not rise again");
        }
    }
    let frame_cycles = DWT::cycle_count().wrapping_sub(rise);
    let total_lines = largest + 1;
    let ms = crate::clock::HZ / 1000;
    if te_rise == te_fall {
        return Err("the line counter does not move");
    }
    if total_lines < 320 {
        return Err("the line counter stays below 320 lines");
    }
    if !(15 * ms..=20 * ms).contains(&frame_cycles) {
        return Err("the frame does not last 15 to 20 ms");
    }
    let t = u32::from(total_lines);
    let blank = ((u32::from(te_fall) + t - u32::from(te_rise) % t) % t) as u16;
    Ok(Refresh {
        te_rise,
        te_fall,
        total_lines,
        blank,
        frame_cycles,
    })
}

/// Wait for vertical blanking to start (low, then high) or, with
/// `blanking` false, to end: the cycles waited, or `None` if the tearing
/// signal did not change within two frames.
pub fn wait_edge(blanking: bool) -> Option<u32> {
    let start = cortex_m::peripheral::DWT::cycle_count();
    wait_level(blanking, TWO_FRAMES)
        .then(|| cortex_m::peripheral::DWT::cycle_count().wrapping_sub(start))
}
