//! The kit draws every screen pixel for pixel as the Pi does: every
//! distinct screen of the board's walks over the decoder corpora at the
//! Pi's 21 × 11, and a sheet of every glyph in every colour, drawn by the
//! Pi's `draw_review` and by `draw_band` in bands of 24 (the kit's), 1, 7
//! and 240 rows.

mod common;

use common::pixels::{compare, corpus_reviews, glyph_sheets, pi_font};
use review_display::{Page, COLS, ROWS};
use review_model::walk::{every_scenario, Bytes, Observer, Scenario, Step, Transcript};
use review_model::{Outcome, Review, UnreadPage};
use std::collections::HashSet;

#[test]
fn every_glyph_in_every_colour_is_drawn_as_the_pi_draws_it() {
    let font = pi_font();
    for (i, (view, page)) in glyph_sheets().iter().enumerate() {
        assert_eq!(page.dropped(), 0);
        compare(&font, view, page).unwrap_or_else(|e| panic!("sheet {i}: {e}"));
    }
}

struct Text(Vec<u8>);

impl Bytes for Text {
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }
}

/// Draws each screen not seen before, both ways.
struct Draw<'f> {
    name: String,
    font: &'f signer_pi::frame::TextFont,
    seen: HashSet<Vec<u8>>,
    scenario: Option<Scenario>,
    steps: u64,
}

impl Observer for Draw<'_> {
    fn start(&mut self, scenario: Scenario) {
        self.scenario = Some(scenario);
    }

    fn after(&mut self, review: &Review, step: Step, _: Outcome, unread: Option<&UnreadPage>) {
        self.steps += 1;
        let mut key = Text(Vec::new());
        let mut page = Page::new();
        let view = match unread {
            Some(p) => {
                review.unread_view(p, &mut Transcript { out: &mut key });
                review.unread_view(p, &mut page);
                signer_core::review::unread_view(review, p)
            }
            None => {
                review.view(&mut Transcript { out: &mut key });
                review.view(&mut page);
                signer_core::review::view(review)
            }
        };
        if !self.seen.insert(key.0) {
            return;
        }
        assert_eq!(
            page.dropped(),
            0,
            "{}: a character outside the glyphs",
            self.name
        );
        if let Err(e) = compare(self.font, &view, &page) {
            panic!(
                "{} at {COLS}x{ROWS}, {:?}, step {} ({step:?}): {e}",
                self.name, self.scenario, self.steps
            );
        }
    }
}

fn seed(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "the Pi rasterises every glyph of every screen: run in release (`just test-review-display`)"
)]
fn every_screen_of_the_corpora_is_drawn_as_the_pi_draws_it() {
    let reviews = corpus_reviews();
    assert!(reviews.len() >= 240, "only {} reviews", reviews.len());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (screens, steps) = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let font = pi_font();
                    let (mut screens, mut steps) = (0usize, 0u64);
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some((name, text)) = reviews.get(i) else {
                            break;
                        };
                        let mut bits = vec![0u8; review_model::state_bytes(text.len())];
                        let mut d = Draw {
                            name: name.clone(),
                            font: &font,
                            seen: HashSet::new(),
                            scenario: None,
                            steps: 0,
                        };
                        every_scenario(
                            text,
                            COLS,
                            ROWS,
                            &mut bits,
                            seed(name),
                            review_model::walk::BOARD,
                            &mut d,
                        )
                        .expect("a decoder review is reviewable");
                        screens += d.seen.len();
                        steps += d.steps;
                    }
                    (screens, steps)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap())
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1))
    });
    println!(
        "{} reviews at {COLS}x{ROWS}: {steps} presses, {screens} distinct screens drawn by the Pi and the kit, \
         in bands of 24, 1, 7 and 240 rows, every pixel equal",
        reviews.len()
    );
    assert!(screens > 100_000, "only {screens} screens");
}
