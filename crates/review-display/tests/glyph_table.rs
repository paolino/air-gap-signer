//! The committed glyph table is what the Pi's font gives at 18 px with
//! the workspace's `fontdue` (the Pi's): regenerated here and compared.

mod common;

use common::glyph_table;

#[test]
fn the_glyph_table_is_the_pi_fonts() {
    let (source, coverage) = glyph_table::generate();
    assert_eq!(
        include_str!("../src/glyphs.rs"),
        source,
        "src/glyphs.rs differs: cargo run -p review-display --example glyph_table"
    );
    assert!(
        include_bytes!("../src/glyphs.bin")[..] == coverage[..],
        "src/glyphs.bin differs: cargo run -p review-display --example glyph_table"
    );
}

#[test]
fn the_grid_is_the_pis() {
    let font = signer_pi::frame::TextFont::mono(glyph_table::PX);
    // FbDisplay::cols and ::rows, at 240 x 240 with a 4-pixel stripe.
    let cols = (240 - 4 - font.ink_right) / font.advance + 1;
    let rows = (240 - font.ink_bottom) / font.line_height + 1;
    assert_eq!((review_display::COLS, review_display::ROWS), (cols, rows));
    assert_eq!((cols, rows), (21, 11));
}
