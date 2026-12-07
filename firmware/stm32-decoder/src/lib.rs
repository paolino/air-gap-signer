//! What the decoder firmware's images share: the clock, the kit's display
//! driver and register access.

#![no_std]

pub mod clock;
pub mod controls;
pub mod lcd;
pub mod panel;
pub mod stack;

/// Write a 32-bit peripheral register.
pub fn write32(addr: usize, value: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, value) }
}

/// Read a 32-bit peripheral register.
pub fn read32(addr: usize) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// Set the bits of `mask` in a register to `value`.
pub fn modify32(addr: usize, mask: u32, value: u32) {
    write32(addr, (read32(addr) & !mask) | (value & mask));
}

/// Busy-wait `cycles` processor cycles (the cycle counter must run).
pub fn spin(cycles: u32) {
    let start = cortex_m::peripheral::DWT::cycle_count();
    while cortex_m::peripheral::DWT::cycle_count().wrapping_sub(start) < cycles {}
}

/// Busy-wait `ms` milliseconds at [`clock::HZ`].
pub fn delay_ms(ms: u32) {
    for _ in 0..ms {
        spin(clock::HZ / 1000);
    }
}

/// Receive `tx` into `receive`, check it, and write its review into
/// `text`: the review's text, or `None` when the decoder refuses the
/// transaction or the review does not fit.
pub fn review_text<'t>(
    tx: &[u8],
    receive: &mut [u8; cardano_tx::MAX_TX_BYTES],
    ws: &mut cardano_tx::Workspace,
    text: &'t mut [u8],
) -> Option<&'t str> {
    cardano_tx::check_size(tx.len()).ok()?;
    let received = &mut receive[..tx.len()];
    received.copy_from_slice(tx);
    let checked = cardano_tx::check(received, ws).ok()?;
    let mut sink = TextSink { buf: text, len: 0 };
    cardano_tx::write(received, &checked, ws, &mut sink, None).ok()?;
    let len = sink.len;
    core::str::from_utf8(&text[..len]).ok()
}

/// A sink that keeps the review's text.
pub struct TextSink<'a> {
    pub buf: &'a mut [u8],
    pub len: usize,
}

impl cardano_tx::Sink for TextSink<'_> {
    fn write(&mut self, text: &str) -> Result<(), cardano_tx::Full> {
        let end = self.len + text.len();
        let room = self.buf.get_mut(self.len..end).ok_or(cardano_tx::Full)?;
        room.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// The band of pixel rows drawn at a time.
pub type Band = [u16; review_display::WIDTH * review_display::BAND_ROWS];

/// How a page's write met the panel's refresh.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tear {
    /// Bands the refresh reached before they were written, or written
    /// more than three quarters of a frame after the start (where the line
    /// count could alias).
    pub crossings: u32,
    /// The smallest margin, in lines, between the refresh and a band's
    /// first row when the band was written.
    pub min_margin: i32,
    /// Cycles waited before the write started.
    pub waited: u32,
    /// The wait timed out: the page was written untimed.
    pub no_signal: bool,
}

/// When a page's write starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// As the refresh passes the last shown row, 239: the product's way;
    /// it reaches row 0 again 94 lines (4.65 ms) later.
    PastShownRows,
    /// As the tearing signal rises, 2 lines before row 0: a control that
    /// must cross the refresh in band 0.
    AtRise,
    /// 3 ms after the signal falls, the refresh near row 60: a control
    /// that must cross it.
    Late,
}

/// Draw `page` on the panel band by band, each band in its own window,
/// starting as the refresh passes the last shown row, so the write stays
/// ahead of it down the same rows (memory access order `0x00`). After each
/// band the refresh's row is read and the band's margin computed. `skip`
/// leaves one band out (a control).
pub fn draw_page(
    page: &review_display::Page,
    band: &mut Band,
    skip: Option<usize>,
    refresh: &lcd::Refresh,
) -> Tear {
    draw_page_from(page, band, skip, refresh, Start::PastShownRows)
}

/// [`draw_page`], started as `start` says.
///
/// From the row `row0` the refresh is on when the write starts, it next
/// reaches band `k` (rows `24k ..`) after `d = (24k − row0) mod
/// total_lines` lines, or at once if `row0` is inside the band. Band `k`
/// is tear-free if fewer than `d` lines have passed when it is written:
/// the margin is `d` minus the lines passed.
pub fn draw_page_from(
    page: &review_display::Page,
    band: &mut Band,
    skip: Option<usize>,
    refresh: &lcd::Refresh,
    start: Start,
) -> Tear {
    use cortex_m::peripheral::DWT;
    use review_display::{draw_band, BAND_ROWS, HEIGHT, WIDTH};
    let mut tear = Tear {
        min_margin: i32::MAX,
        ..Tear::default()
    };
    let waited = match start {
        Start::PastShownRows => lcd::wait_past_shown_rows(refresh),
        Start::AtRise => lcd::wait_edge(true),
        Start::Late => lcd::wait_edge(true).and_then(|_| {
            let w = lcd::wait_edge(false);
            spin(3 * clock::HZ / 1000);
            w
        }),
    };
    match waited {
        Some(w) => tear.waited = w,
        None => tear.no_signal = true,
    }
    let t0 = DWT::cycle_count();
    let total = i32::from(refresh.total_lines);
    let row0 = i32::from(refresh.row(lcd::scan_line_agreed()));
    for (k, y0) in (0..HEIGHT).step_by(BAND_ROWS).enumerate() {
        let rows = BAND_ROWS.min(HEIGHT - y0);
        let b = &mut band[..rows * WIDTH];
        draw_band(page, y0, b);
        if Some(k) != skip {
            lcd::write_rows(y0, b);
        }
        let row = i32::from(refresh.row(lcd::scan_line_agreed()));
        // Within three quarters of a frame no lap of the counter can alias,
        // and the slowest page measured (7.93 ms) stays well inside.
        let same_frame = DWT::cycle_count().wrapping_sub(t0) < refresh.frame_cycles / 4 * 3;
        let margin = review_display::refresh::band_margin(row0, row, y0 as i32, rows as i32, total);
        tear.min_margin = tear.min_margin.min(margin);
        if margin <= 0 || !same_frame {
            tear.crossings += 1;
        }
    }
    tear
}
