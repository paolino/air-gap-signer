//! Writes `src/glyphs.rs` and `src/glyphs.bin` from the Pi's font.
//!
//!   cargo run -p review-display --example glyph_table

#[path = "../tests/common/glyph_table.rs"]
mod glyph_table;

fn main() {
    let (source, coverage) = glyph_table::generate();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    std::fs::write(src.join("glyphs.rs"), source).expect("write glyphs.rs");
    std::fs::write(src.join("glyphs.bin"), &coverage).expect("write glyphs.bin");
    println!("{} bytes of coverage", coverage.len());
}
