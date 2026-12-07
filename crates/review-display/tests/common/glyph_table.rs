//! Builds the glyph table from the Pi's font, as the Pi rasterises it at
//! run time (`signer_pi::frame::TextFont`, `Frame::draw_text`): the same
//! font file, the same `fontdue`, the same size and metrics.

/// The Pi's review font size, in pixels.
pub const PX: f32 = 18.0;

/// The font file the Pi draws with.
pub const FONT: &[u8] = include_bytes!("../../../signer-pi/assets/DejaVuSansMono.ttf");

/// The characters a screen holds, in glyph order: printable ASCII, `…`, `›`.
pub fn characters() -> Vec<char> {
    (' '..='~').chain(['…', '›']).collect()
}

/// `glyphs.rs` and `glyphs.bin`, as committed.
pub fn generate() -> (String, Vec<u8>) {
    let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default())
        .expect("the Pi's font parses");
    let line = font
        .horizontal_line_metrics(PX)
        .expect("horizontal metrics");
    // As TextFont::load.
    let advance = font.metrics('M', PX).advance_width.round() as i32;
    let ascent = line.ascent.ceil() as i32;
    let line_height = line.new_line_size.ceil() as i32;
    let chars = characters();
    let ink_right = chars
        .iter()
        .map(|&c| {
            let m = font.metrics(c, PX);
            m.xmin + m.width as i32
        })
        .max()
        .unwrap_or(0)
        .max(advance);
    let ink_bottom = chars
        .iter()
        .map(|&c| ascent - font.metrics(c, PX).ymin)
        .max()
        .unwrap_or(ascent)
        .max(0);
    let mut coverage = Vec::new();
    let mut table = String::new();
    for &c in &chars {
        let (m, cov) = font.rasterize(c, PX);
        // As Frame::draw_text: the glyph's top, from the top of its line.
        let top = ascent - m.height as i32 - m.ymin;
        table.push_str(&format!(
            "    Glyph {{ offset: {}, width: {}, height: {}, left: {}, top: {} }}, // {:?}\n",
            coverage.len(),
            m.width,
            m.height,
            m.xmin,
            top,
            c
        ));
        coverage.extend_from_slice(&cov);
    }
    let source = format!(
        "// Generated from crates/signer-pi/assets/DejaVuSansMono.ttf at {PX} px by\n\
         // `cargo run -p review-display --example glyph_table`; checked by\n\
         // tests/glyph_table.rs. Do not edit.\n\
         \n\
         use crate::Glyph;\n\
         \n\
         /// Horizontal advance of every character, in pixels.\n\
         pub const ADVANCE: usize = {advance};\n\
         /// Distance between baselines, in pixels.\n\
         pub const LINE_HEIGHT: usize = {line_height};\n\
         /// How far right of its cell's left edge any glyph inks (exclusive).\n\
         pub const INK_RIGHT: usize = {ink_right};\n\
         /// How far below the top of its line any glyph inks (exclusive).\n\
         pub const INK_BOTTOM: usize = {ink_bottom};\n\
         \n\
         /// One byte of coverage per pixel, glyph after glyph, row by row.\n\
         pub static COVERAGE: &[u8; {len}] = include_bytes!(\"glyphs.bin\");\n\
         \n\
         /// Printable ASCII from the space, then `…` and `›`.\n\
         #[rustfmt::skip]\n\
         pub static GLYPHS: [Glyph; {n}] = [\n{table}];\n",
        len = coverage.len(),
        n = chars.len(),
    );
    (source, coverage)
}
