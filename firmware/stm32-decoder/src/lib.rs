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

/// Draw `page` on the panel band by band, each band in its own window;
/// `skip` leaves one band out (a control).
pub fn draw_page(page: &review_display::Page, band: &mut Band, skip: Option<usize>) {
    use review_display::{draw_band, BAND_ROWS, HEIGHT, WIDTH};
    for (k, y0) in (0..HEIGHT).step_by(BAND_ROWS).enumerate() {
        let rows = BAND_ROWS.min(HEIGHT - y0);
        let b = &mut band[..rows * WIDTH];
        draw_band(page, y0, b);
        // Not drawn yet: the board check must fail first.
        let _ = (k, skip, b);
    }
}
