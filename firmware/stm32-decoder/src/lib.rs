//! What the decoder firmware's images share: the clock, the kit's display
//! driver and register access.

#![no_std]

pub mod clock;
pub mod lcd;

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
    /// Bands whose first row the refresh had reached before the band was
    /// written (or a write that outlasted the frame's visible part).
    pub crossings: u32,
    /// The smallest distance, in rows, between a band's first row and the
    /// row the refresh was on when that band was written.
    pub min_margin: i32,
    /// Cycles waited for blanking to start.
    pub waited: u32,
    /// The tearing signal did not rise: the page was written untimed.
    pub no_signal: bool,
}

/// Draw `page` on the panel band by band, each band in its own window,
/// starting when vertical blanking starts so the write stays ahead of the
/// refresh, which runs down the same rows (memory access order `0x00`);
/// after each band, the refresh's line read back and compared with the
/// band's first row. `skip` leaves one band out (a control).
pub fn draw_page(
    page: &review_display::Page,
    band: &mut Band,
    skip: Option<usize>,
    refresh: &lcd::Refresh,
) -> Tear {
    draw_page_from(page, band, skip, refresh, true)
}

/// [`draw_page`], started when blanking starts or, as a control that must
/// tear, when it ends and the refresh starts down the rows.
pub fn draw_page_from(
    page: &review_display::Page,
    band: &mut Band,
    skip: Option<usize>,
    refresh: &lcd::Refresh,
    at_blanking: bool,
) -> Tear {
    use cortex_m::peripheral::DWT;
    use review_display::{draw_band, BAND_ROWS, HEIGHT, WIDTH};
    let mut tear = Tear {
        min_margin: i32::MAX,
        ..Tear::default()
    };
    match lcd::wait_edge(at_blanking) {
        Some(w) => tear.waited = w,
        None => tear.no_signal = true,
    }
    let start = DWT::cycle_count();
    for (k, y0) in (0..HEIGHT).step_by(BAND_ROWS).enumerate() {
        let rows = BAND_ROWS.min(HEIGHT - y0);
        let b = &mut band[..rows * WIDTH];
        draw_band(page, y0, b);
        if Some(k) != skip {
            lcd::write_rows(y0, b);
        }
        let line = lcd::scan_line();
        let elapsed = DWT::cycle_count().wrapping_sub(start);
        // The row being refreshed, or -1 while still in blanking.
        let row = if line >= refresh.first_visible && line <= refresh.last_line {
            i32::from(line - refresh.first_visible)
        } else {
            -1
        };
        let margin = y0 as i32 - row;
        tear.min_margin = tear.min_margin.min(margin);
        if margin <= 0 || elapsed >= refresh.frame_cycles - refresh.blank_cycles {
            tear.crossings += 1;
        }
    }
    tear
}
