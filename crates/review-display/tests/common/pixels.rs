//! Frames drawn by the Pi's code and by the kit's, and the inputs both
//! are drawn from.

use review_display::{draw_band, Page, HEIGHT, WIDTH};
use review_model::{RowMarks, Screen, ScreenKind};
use signer_core::review::{Row, View};
use signer_pi::display::{draw_review, REVIEW_COLOURS};
use signer_pi::frame::{Frame, TextFont};
use std::path::{Path, PathBuf};

/// The Pi's review font.
pub fn pi_font() -> TextFont {
    TextFont::mono(super::glyph_table::PX)
}

/// The screen as the Pi draws it, row-major RGB 565.
pub fn pi_frame(font: &TextFont, view: &View) -> Vec<u16> {
    let mut frame = Frame::new(WIDTH, HEIGHT);
    draw_review(&mut frame, font, &REVIEW_COLOURS, view);
    (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
        .map(|(x, y)| frame.pixel(x, y))
        .collect()
}

/// The screen as the kit draws it, in bands of `rows` pixel rows.
pub fn kit_frame(page: &Page, rows: usize) -> Vec<u16> {
    let mut frame = vec![0xAAAA; WIDTH * HEIGHT];
    for y0 in (0..HEIGHT).step_by(rows) {
        let end = (y0 + rows).min(HEIGHT);
        draw_band(page, y0, &mut frame[y0 * WIDTH..end * WIDTH]);
    }
    frame
}

/// The first pixel that differs: `(x, y, pi, kit)`.
pub fn first_difference(pi: &[u16], kit: &[u16]) -> Option<(usize, usize, u16, u16)> {
    pi.iter()
        .zip(kit)
        .position(|(a, b)| a != b)
        .map(|i| (i % WIDTH, i / WIDTH, pi[i], kit[i]))
}

/// Band heights drawn: the kit's, a single row, one that is prime to the
/// line height, and the whole screen at once.
pub const BAND_HEIGHTS: [usize; 4] = [review_display::BAND_ROWS, 1, 7, HEIGHT];

/// Draw `view` and `page` (the same screen) by the Pi and by the kit in
/// every band height; the first difference, named.
pub fn compare(font: &TextFont, view: &View, page: &Page) -> Result<(), String> {
    let pi = pi_frame(font, view);
    for rows in BAND_HEIGHTS {
        let kit = kit_frame(page, rows);
        if let Some((x, y, a, b)) = first_difference(&pi, &kit) {
            return Err(format!(
                "bands of {rows} rows: pixel ({x}, {y}) is {a:#06x} on the Pi, {b:#06x} on the kit"
            ));
        }
        if kit.contains(&SENTINEL) {
            return Err(format!("bands of {rows} rows: the sentinel blue is drawn"));
        }
    }
    Ok(())
}

/// The blue the board fills the panel with before a page: no page holds it.
pub const SENTINEL: u16 = 0x001F;

/// A screen written to both a [`View`] (the Pi) and a [`Page`] (the kit).
pub fn sheet(kind: ScreenKind, header: &str, rows: &[(&str, RowMarks)]) -> (View, Page) {
    let mut page = Page::new();
    page.begin(kind);
    for (text, marks) in std::iter::once((
        header,
        RowMarks {
            header: true,
            ..RowMarks::default()
        },
    ))
    .chain(rows.iter().copied())
    {
        page.begin_row(marks);
        page.text(text);
        page.end_row();
    }
    let view = match kind {
        ScreenKind::Overview => View::Overview {
            header: header.into(),
            rows: rows
                .iter()
                .map(|(t, m)| Row {
                    text: (*t).into(),
                    selected: m.selected,
                    pending: m.pending,
                    waived: m.waived,
                })
                .collect(),
        },
        ScreenKind::Detail => View::Detail {
            header: header.into(),
            rows: rows.iter().map(|(t, _)| (*t).into()).collect(),
        },
    };
    (view, page)
}

/// Every glyph, 21 to a row, in every combination of marks, as an
/// overview and as a value's page.
pub fn glyph_sheets() -> Vec<(View, Page)> {
    let all: Vec<char> = super::glyph_table::characters();
    let lines: Vec<String> = all
        .chunks(review_display::COLS)
        .map(|c| c.iter().collect())
        .collect();
    let mut sheets = Vec::new();
    for bits in 0..8u8 {
        let marks = RowMarks {
            header: false,
            selected: bits & 1 != 0,
            pending: bits & 2 != 0,
            waived: bits & 4 != 0,
        };
        let rows: Vec<(&str, RowMarks)> = lines.iter().map(|l| (l.as_str(), marks)).collect();
        sheets.push(sheet(
            ScreenKind::Overview,
            &lines[bits as usize % lines.len()],
            &rows,
        ));
    }
    let rows: Vec<(&str, RowMarks)> = lines
        .iter()
        .chain(lines.iter())
        .take(review_display::ROWS - 1)
        .map(|l| (l.as_str(), RowMarks::default()))
        .collect();
    sheets.push(sheet(ScreenKind::Detail, "…›~`_|gjpqy", &rows));
    sheets
}

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every decoder corpus review, as `(name, review text)`.
pub fn corpus_reviews() -> Vec<(String, String)> {
    let mut reviews = Vec::new();
    for dir in [
        "firmware/stm32-decoder/inputs",
        "hardware/stm32-measurements/decoder-footprint/inputs",
        "interpreters/cardano-tx/tests/mainnet",
        "interpreters/cardano-tx/tests/fixtures",
    ] {
        let mut files: Vec<_> = std::fs::read_dir(repo().join(dir))
            .unwrap_or_else(|e| panic!("{dir}: {e}"))
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "cbor"))
            .collect();
        files.sort();
        assert!(!files.is_empty(), "{dir} holds no inputs");
        for f in files {
            let tx = std::fs::read(&f).unwrap();
            if let Ok(text) = cardano_tx::describe(&tx) {
                if text.len() <= cardano_tx::REVIEW_MAX {
                    // Named from the repository's root, so the walks' seeds, and
                    // so the presses, do not depend on where the checkout lies.
                    let name = f
                        .strip_prefix(repo())
                        .expect("under the repository")
                        .display()
                        .to_string();
                    reviews.push((name, text));
                }
            }
        }
    }
    reviews
}
