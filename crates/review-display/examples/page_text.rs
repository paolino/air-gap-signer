//! What a transaction's first page shows, row by row, with each row's
//! colour and cursor, at 21 x 11: the operator's checklist for the demo is
//! this output, not text written by hand.
//!
//!   cargo run -p review-display --example page_text -- <transaction.cbor>

use review_display::{glyph_index, shades_for, Page, ACCENT, COLS, PENDING, ROWS, TEXT, WAIVED};
use review_model::Review;

fn main() {
    let path = std::env::args().nth(1).expect("a transaction file");
    let tx = std::fs::read(&path).expect("the transaction");
    let text = cardano_tx::describe(&tx).expect("a review");
    let mut bits = vec![0u8; review_model::state_bytes(text.len())];
    let review = Review::new(&text, COLS, ROWS, &mut bits).expect("reviewable");
    let mut page = Page::new();
    review.view(&mut page);
    let chars: Vec<char> = (' '..='~').chain(['…', '›']).collect();
    assert!(chars.iter().all(|&c| glyph_index(c).is_some()));
    for i in 0..page.rows() {
        let (glyphs, m) = page.row(i);
        let text: String = glyphs.iter().map(|&g| chars[g as usize]).collect();
        let shades = shades_for(page.kind(), m);
        let colour = [
            (&ACCENT, "amber"),
            (&PENDING, "red"),
            (&WAIVED, "grey"),
            (&TEXT, "white"),
        ]
        .iter()
        .find(|(s, _)| std::ptr::eq(*s, shades))
        .map_or("?", |(_, name)| name);
        let cursor = if m.selected {
            ", amber stripe at the right edge"
        } else {
            ""
        };
        println!("{:>2}  {colour:<5}  `{text}`{cursor}", i);
    }
}
