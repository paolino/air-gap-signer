//! The shared loops' screens on the kit's panel: the review's pages through
//! `review_display`, messages and the PIN's count as wrapped text, each
//! written as the refresh passes the last shown row, and each timed.

use crate::{controls, draw_page, lcd, Band};
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use cortex_m::peripheral::DWT;
use panel_input::replay::{Digest, Happened, Observer, Panel};
use review_display::{Page, COLS};
use review_model::{Review, RowMarks, Screen, ScreenKind};

/// `text` as a page: words wrapped at the grid's columns.
pub fn text_page(page: &mut Page, text: &str) {
    page.begin(ScreenKind::Overview);
    let mut row = [0u8; COLS];
    let mut len = 0;
    let flush = |page: &mut Page, row: &[u8]| {
        page.begin_row(RowMarks::default());
        page.text(core::str::from_utf8(row).unwrap_or(""));
        page.end_row();
    };
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        for chunk in word.as_bytes().chunks(COLS) {
            let gap = usize::from(len > 0);
            if len + gap + chunk.len() > COLS {
                flush(page, &row[..len]);
                len = 0;
            }
            if len > 0 {
                row[len] = b' ';
                len += 1;
            }
            row[len..len + chunk.len()].copy_from_slice(chunk);
            len += chunk.len();
        }
    }
    if len > 0 {
        flush(page, &row[..len]);
    }
}

/// A line of text kept on the stack.
pub struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    pub const fn new() -> Self {
        Line {
            buf: [0; 160],
            len: 0,
        }
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Default for Line {
    fn default() -> Self {
        Self::new()
    }
}

impl Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        let room = self.buf.get_mut(self.len..end).ok_or(fmt::Error)?;
        room.copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// Pages whose drawing time is kept.
pub const DRAWS: usize = 32;

/// When the last event was decided, in cycles, until its page is written.
static EVENT_AT: AtomicU32 = AtomicU32::new(0);
static EVENT_PENDING: AtomicBool = AtomicBool::new(false);

/// Notes the cycle count of each event, for the time to its page.
pub struct EventClock;

impl Observer for EventClock {
    fn happened(&mut self, _: u32, what: Happened) {
        if matches!(what, Happened::Button(_) | Happened::Progress(_)) {
            EVENT_AT.store(DWT::cycle_count(), Relaxed);
            EVENT_PENDING.store(true, Relaxed);
        }
    }
}

/// The kit's panel, as the shared loops see it.
pub struct LcdPanel<'a> {
    band: &'a mut Band,
    refresh: &'a lcd::Refresh,
    page: Page,
    /// The secrecy control: append the last move to the count.
    pub leak: bool,
    /// Keep each page's drawing time (the drawing control): the first
    /// [`DRAWS`] pages, as (first millisecond, last millisecond, cycles).
    pub report_draws: bool,
    pub draws: [(u32, u32, u32); DRAWS],
    pub draws_kept: usize,
    /// Every page as drawn: its kind, rows, marks and characters.
    pub drawn: Digest,
    pub pages: u32,
    pub slowest_draw: u32,
    pub slowest_event: u32,
    pub crossings: u32,
    pub min_margin: i32,
}

impl<'a> LcdPanel<'a> {
    pub fn new(band: &'a mut Band, refresh: &'a lcd::Refresh) -> Self {
        EVENT_PENDING.store(false, Relaxed);
        LcdPanel {
            band,
            refresh,
            page: Page::new(),
            leak: false,
            report_draws: false,
            draws: [(0, 0, 0); DRAWS],
            draws_kept: 0,
            drawn: Digest::default(),
            pages: 0,
            slowest_draw: 0,
            slowest_event: 0,
            crossings: 0,
            min_margin: i32::MAX,
        }
    }

    fn show(&mut self) {
        self.drawn.bytes(&[0xf0, self.page.kind() as u8]);
        for i in 0..self.page.rows() {
            let (text, m) = self.page.row(i);
            let marks = u8::from(m.header)
                | u8::from(m.selected) << 1
                | u8::from(m.pending) << 2
                | u8::from(m.waived) << 3;
            self.drawn.bytes(&[0xf1, marks]);
            self.drawn.bytes(text);
        }
        let start_wall = controls::wall();
        controls::DRAWING.store(true, Relaxed);
        let t0 = DWT::cycle_count();
        let tear = draw_page(&self.page, self.band, None, self.refresh);
        let t1 = DWT::cycle_count();
        controls::DRAWING.store(false, Relaxed);
        let draw = t1.wrapping_sub(t0);
        self.pages += 1;
        self.slowest_draw = self.slowest_draw.max(draw);
        self.crossings += tear.crossings;
        self.min_margin = self.min_margin.min(tear.min_margin);
        if EVENT_PENDING.swap(false, Relaxed) {
            let event = t1.wrapping_sub(EVENT_AT.load(Relaxed));
            self.slowest_event = self.slowest_event.max(event);
        }
        if self.report_draws && self.draws_kept < DRAWS {
            self.draws[self.draws_kept] = (start_wall, controls::wall(), draw);
            self.draws_kept += 1;
        }
    }
}

impl Panel for LcdPanel<'_> {
    fn review(&mut self, review: &Review) {
        review.view(&mut self.page);
        self.show();
    }

    fn message(&mut self, text: &str) {
        text_page(&mut self.page, text);
        self.show();
    }

    fn pin_count(&mut self, accepted: usize, prompt: &str) {
        let mut line = Line::new();
        let _ = panel_input::write_pin_count(&mut line, accepted, prompt);
        if self.leak {
            let mut buf = [0; 7];
            let _ = write!(
                line,
                " {}",
                controls::letters(controls::last_move(), &mut buf)
            );
        }
        text_page(&mut self.page, line.as_str());
        self.show();
    }
}
