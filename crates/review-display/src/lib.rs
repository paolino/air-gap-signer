//! The transaction review drawn as the Pi draws it on its 240 × 240 panel
//! (`signer-pi`'s `FbDisplay::show_review`): DejaVu Sans Mono at 18 px,
//! anti-aliased, in the Pi's colours, at the Pi's positions; here into
//! RGB 565 pixels a band of rows at a time, with no heap, so the STM32
//! kit's display draws a page without holding a frame.
//!
//! A [`Page`] keeps one screen as the review model writes it
//! ([`review_model::Screen`]); [`draw_band`] writes pixel rows of it.

#![no_std]

use review_model::{RowMarks, Screen, ScreenKind};

mod glyphs;
pub use glyphs::{ADVANCE, INK_BOTTOM, INK_RIGHT, LINE_HEIGHT};

/// The panel's width and height, in pixels.
pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 240;
/// Width of the cursor stripe at the right edge, in pixels.
pub const CURSOR_WIDTH: usize = 4;
/// Pixel rows the kit draws at a time.
pub const BAND_ROWS: usize = 24;
/// Screens of each full walk the board draws and reads back: the first.
pub const BOARD_SCREENS: usize = 1_000;

/// Columns whose glyphs, overhang included, all end before the cursor
/// stripe; rows whose glyphs, descenders included, all land on the panel:
/// `FbDisplay::cols` and `FbDisplay::rows` at 18 px.
pub const COLS: usize = (WIDTH - CURSOR_WIDTH - INK_RIGHT) / ADVANCE + 1;
pub const ROWS: usize = (HEIGHT - INK_BOTTOM) / LINE_HEIGHT + 1;

/// The most rows and characters per row a [`Page`] keeps.
pub const MAX_ROWS: usize = 16;
pub const MAX_COLS: usize = 32;

/// Where one glyph's coverage is and where it inks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    /// Start in [`glyphs::COVERAGE`].
    pub offset: u16,
    pub width: u8,
    pub height: u8,
    /// Left of the cell's left edge (negative) or right of it, in pixels.
    pub left: i8,
    /// Below the top of the line, in pixels.
    pub top: i8,
}

/// An 8-bit-per-channel colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Pack into RGB 565.
    pub const fn to_565(self) -> u16 {
        let Rgb(r, g, b) = self;
        ((r as u16 >> 3) << 11) | ((g as u16 >> 2) << 5) | (b as u16 >> 3)
    }
}

/// Mix `fg` over `bg` by glyph `coverage` (0 = background, 255 =
/// foreground), rounded, packed: `signer-pi`'s `frame::blend`.
pub const fn blend(fg: Rgb, bg: Rgb, coverage: u8) -> u16 {
    let a = coverage as u16;
    const fn mix(f: u8, b: u8, a: u16) -> u8 {
        ((f as u16 * a + b as u16 * (255 - a) + 127) / 255) as u8
    }
    Rgb(mix(fg.0, bg.0, a), mix(fg.1, bg.1, a), mix(fg.2, bg.2, a)).to_565()
}

/// The review's colours on the Pi (`FbDisplay`).
pub mod colour {
    use super::Rgb;
    pub const TEXT: Rgb = Rgb(240, 240, 240);
    pub const BACKGROUND: Rgb = Rgb(0, 0, 0);
    /// The header.
    pub const ACCENT: Rgb = Rgb(250, 190, 40);
    /// Rows that still need attention before Confirm counts.
    pub const PENDING: Rgb = Rgb(255, 110, 100);
    /// The cursor stripe.
    pub const CURSOR: Rgb = Rgb(250, 190, 40);
    /// Rows accepted without being read.
    pub const WAIVED: Rgb = Rgb(120, 120, 120);
}

/// A colour's 256 blends over the background, one per coverage value.
pub type Shades = [u16; 256];

const fn shades(fg: Rgb) -> Shades {
    let mut t = [0u16; 256];
    let mut c = 0;
    while c < 256 {
        t[c] = blend(fg, colour::BACKGROUND, c as u8);
        c += 1;
    }
    t
}

/// The blends of every colour text is drawn in.
pub static TEXT: Shades = shades(colour::TEXT);
pub static ACCENT: Shades = shades(colour::ACCENT);
pub static PENDING: Shades = shades(colour::PENDING);
pub static WAIVED: Shades = shades(colour::WAIVED);

/// The glyph number of a character a screen may hold, or `None`.
pub fn glyph_index(c: char) -> Option<u8> {
    match c {
        ' '..='~' => Some(c as u8 - b' '),
        '…' => Some(95),
        '›' => Some(96),
        _ => None,
    }
}

/// One screen as the review model writes it: its kind, the header and the
/// body rows, each as glyph numbers, with their marks.
#[derive(Debug, Clone)]
pub struct Page {
    kind: ScreenKind,
    /// Row 0 is the header.
    text: [[u8; MAX_COLS]; MAX_ROWS],
    len: [u8; MAX_ROWS],
    marks: [RowMarks; MAX_ROWS],
    rows: usize,
    open: bool,
    /// Characters outside the glyphs, and rows or characters past the
    /// page's room: a broken `Screen` contract, not drawn.
    dropped: u32,
}

impl Default for Page {
    fn default() -> Self {
        Self::new()
    }
}

impl Page {
    pub const fn new() -> Self {
        Self {
            kind: ScreenKind::Overview,
            text: [[0; MAX_COLS]; MAX_ROWS],
            len: [0; MAX_ROWS],
            marks: [RowMarks {
                header: false,
                selected: false,
                pending: false,
                waived: false,
            }; MAX_ROWS],
            rows: 0,
            open: false,
            dropped: 0,
        }
    }

    pub fn kind(&self) -> ScreenKind {
        self.kind
    }

    /// Rows kept, the header included.
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Characters and rows not kept since the last `begin`.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Row `i`'s glyph numbers and marks.
    pub fn row(&self, i: usize) -> (&[u8], RowMarks) {
        (&self.text[i][..self.len[i] as usize], self.marks[i])
    }
}

impl Screen for Page {
    fn begin(&mut self, kind: ScreenKind) {
        self.kind = kind;
        self.rows = 0;
        self.open = false;
        self.dropped = 0;
    }

    fn begin_row(&mut self, marks: RowMarks) {
        if self.rows == MAX_ROWS {
            self.dropped += 1;
            self.open = false;
            return;
        }
        self.marks[self.rows] = marks;
        self.len[self.rows] = 0;
        self.open = true;
    }

    fn text(&mut self, piece: &str) {
        if !self.open {
            return;
        }
        let row = self.rows;
        for c in piece.chars() {
            let len = self.len[row] as usize;
            match glyph_index(c) {
                Some(g) if len < MAX_COLS => {
                    self.text[row][len] = g;
                    self.len[row] += 1;
                }
                _ => self.dropped += 1,
            }
        }
    }

    fn end_row(&mut self) {
        if self.open {
            self.rows += 1;
            self.open = false;
        }
    }
}

/// The colour a row's text is drawn in: the header amber; on a level, a
/// pending row red, a waived one grey, the others white; every row of a
/// value's page white.
pub fn shades_for(kind: ScreenKind, marks: RowMarks) -> &'static Shades {
    match (marks.header, kind, marks.pending, marks.waived) {
        (true, _, _, _) => &ACCENT,
        (false, ScreenKind::Detail, _, _) => &TEXT,
        (false, ScreenKind::Overview, true, _) => &PENDING,
        (false, ScreenKind::Overview, false, true) => &WAIVED,
        (false, ScreenKind::Overview, false, false) => &TEXT,
    }
}

/// Write the pixel rows `y0 .. y0 + band.len() / WIDTH` of `page` into
/// `band`, row after row, as the Pi draws the whole screen.
pub fn draw_band(page: &Page, y0: usize, band: &mut [u16]) {
    let y1 = (y0 + band.len() / WIDTH).min(HEIGHT);
    band.fill(colour::BACKGROUND.to_565());
    if y0 >= y1 {
        return;
    }
    let clip = Clip { y0, y1 };
    for i in 0..page.rows {
        let (glyphs, marks) = page.row(i);
        let y = i * LINE_HEIGHT;
        let shades = shades_for(page.kind, marks);
        for (k, &g) in glyphs.iter().enumerate() {
            clip.glyph(band, k * ADVANCE, y, &glyphs::GLYPHS[g as usize], shades);
        }
        if marks.selected && !marks.header && page.kind == ScreenKind::Overview {
            // The cursor: a stripe in the right margin, past the last
            // column, so it never covers text.
            clip.fill(
                band,
                WIDTH - CURSOR_WIDTH,
                y,
                CURSOR_WIDTH,
                LINE_HEIGHT,
                colour::CURSOR.to_565(),
            );
        }
    }
}

/// The pixel rows `y0 .. y1` a band holds.
struct Clip {
    y0: usize,
    y1: usize,
}

impl Clip {
    /// A glyph whose cell's top-left corner is (`x`, `y`): each pixel it
    /// covers at all set to its shade, as `Frame::draw_text` does.
    fn glyph(&self, band: &mut [u16], x: usize, y: usize, g: &Glyph, shades: &Shades) {
        let (w, h) = (g.width as usize, g.height as usize);
        let left = x as i32 + g.left as i32;
        let top = y as i32 + g.top as i32;
        for j in 0..h {
            let py = top + j as i32;
            if py < self.y0 as i32 || py >= self.y1 as i32 {
                continue;
            }
            let row = (py as usize - self.y0) * WIDTH;
            let cov = &glyphs::COVERAGE[g.offset as usize + j * w..][..w];
            for (i, &c) in cov.iter().enumerate() {
                let px = left + i as i32;
                if c != 0 && px >= 0 && (px as usize) < WIDTH {
                    band[row + px as usize] = shades[c as usize];
                }
            }
        }
    }

    /// A rectangle, clipped to the band and the panel.
    fn fill(&self, band: &mut [u16], x: usize, y: usize, w: usize, h: usize, c: u16) {
        for py in y.max(self.y0)..(y + h).min(self.y1) {
            let row = (py - self.y0) * WIDTH;
            for px in x..(x + w).min(WIDTH) {
                band[row + px] = c;
            }
        }
    }
}

/// Whether a band written while a panel refreshes its rows in turn shows
/// old and new rows in one frame.
pub mod refresh {
    /// The margin, in refreshed lines, by which a band (rows `first ..
    /// first + rows`) was written ahead of the refresh, for a write that
    /// started with the refresh on row `row0` and whose band was written
    /// with the refresh on row `row`, on a panel of `total` lines a frame
    /// (rows past the shown ones and the porches included).
    ///
    /// From `row0` the refresh next reaches the band after `d = (first −
    /// row0) mod total` lines, or at once if `row0` is inside the band;
    /// `passed = (row − row0) mod total` lines have gone by when the band is
    /// written (the caller makes sure that is less than a frame). The band
    /// is clean if `passed < d`: the margin is `d − passed`, and 0 or less
    /// is a tear.
    pub fn band_margin(row0: i32, row: i32, first: i32, rows: i32, total: i32) -> i32 {
        let until_band = if (first..first + rows).contains(&row0) {
            0
        } else {
            (first - row0).rem_euclid(total)
        };
        until_band - (row - row0).rem_euclid(total)
    }
}
