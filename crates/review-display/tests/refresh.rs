//! The tearing rule over the panel as measured on the board (smoke run 5:
//! 334 lines a frame of 4,133,268 cycles at 250 MHz, 49.5 µs a line; row 0
//! refreshed at the tearing signal's fall, the signal high 2 lines), and a
//! page written in ten bands of 0.55 to 0.79 ms (the slowest page measured
//! took 7.93 ms in all).

use review_display::refresh::band_margin;

const TOTAL: i32 = 334;
const LINE_US: f64 = 49.5;

/// The crossings of a page whose write starts with the refresh on `row0`
/// and whose bands take `band_us` each.
fn crossings(row0: i32, band_us: f64) -> (u32, i32) {
    let (mut crossings, mut min) = (0, i32::MAX);
    for k in 0..10 {
        let written_us = (k + 1) as f64 * band_us;
        let row = row0 + (written_us / LINE_US) as i32;
        let margin = band_margin(row0, row.rem_euclid(TOTAL), 24 * k, 24, TOTAL);
        min = min.min(margin);
        crossings += u32::from(margin <= 0);
    }
    (crossings, min)
}

#[test]
fn a_page_started_past_the_shown_rows_does_not_tear() {
    for row0 in 240..=245 {
        for band_us in [550.0, 793.0] {
            let (c, min) = crossings(row0, band_us);
            assert_eq!(c, 0, "start {row0}, bands of {band_us} µs: margin {min}");
            assert!(min > 50, "start {row0}: margin {min}");
        }
    }
}

#[test]
fn a_page_started_at_the_signal_rise_tears_in_band_0() {
    // The signal rises at counter 333, row (333 - 1) = 332, 2 lines before row 0.
    let (c, _) = crossings(332, 550.0);
    assert!(c >= 1);
}

#[test]
fn a_page_started_3_ms_into_the_shown_rows_tears() {
    // 3 ms after the fall, row 0: about 61 lines down.
    let row0 = (3000.0 / LINE_US) as i32;
    for band_us in [550.0, 793.0] {
        let (c, _) = crossings(row0, band_us);
        assert!(c >= 1, "start {row0}, bands of {band_us} µs");
    }
}

#[test]
fn a_start_inside_a_band_tears_that_band() {
    assert!(band_margin(30, 31, 24, 24, TOTAL) <= 0);
    assert!(band_margin(30, 31, 0, 24, TOTAL) > 0);
}
