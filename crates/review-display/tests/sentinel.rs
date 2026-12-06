//! The board fills the panel with pure blue before it draws a page it
//! reads back, so a band never written shows: no page may hold that blue.
//! Every value `draw_band` writes comes from the background, the stripe or
//! a shade of a text colour.

use review_display::{colour, ACCENT, PENDING, TEXT, WAIVED};

const SENTINEL: u16 = 0x001F;

#[test]
fn no_page_pixel_is_the_sentinel_blue() {
    let mut values: Vec<u16> = [&TEXT, &ACCENT, &PENDING, &WAIVED]
        .iter()
        .flat_map(|s| s.iter().copied())
        .collect();
    values.push(colour::BACKGROUND.to_565());
    values.push(colour::CURSOR.to_565());
    assert_eq!(values.len(), 4 * 256 + 2);
    assert!(!values.contains(&SENTINEL));
    // Shown able to fail: a pure blue text colour shades to it.
    let blue = review_display::blend(review_display::Rgb(0, 0, 255), colour::BACKGROUND, 255);
    assert_eq!(blue, SENTINEL);
}
