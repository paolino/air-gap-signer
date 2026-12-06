//! The host's side of the board's drawing check: for each transaction of an
//! inputs list (`firmware/stm32-decoder/inputs.txt` format), the screens
//! the board draws and reads back (the first `BOARD_SCREENS` of the full
//! walk, at 21 x 11), drawn by `draw_band` in the kit's 24-row bands, and
//! the BLAKE2b-256 digest of their pixels, as the board prints it.
//!
//!   cargo run --release -p review-display --example draw_report -- <list> [repository root]

use blake2::digest::consts::U32;
use blake2::{Blake2b, Digest};
use review_display::{draw_band, Page, BAND_ROWS, BOARD_SCREENS, COLS, HEIGHT, ROWS, WIDTH};
use review_model::walk::{every_scenario, Observer, Only, Scenario, Step};
use review_model::{Outcome, Review, UnreadPage};

struct Screens {
    hasher: Blake2b<U32>,
    screens: usize,
}

impl Observer for Screens {
    fn start(&mut self, _: Scenario) {}

    fn after(&mut self, review: &Review, _: Step, _: Outcome, unread: Option<&UnreadPage>) {
        if self.screens == BOARD_SCREENS {
            return;
        }
        let mut page = Page::new();
        match unread {
            Some(p) => review.unread_view(p, &mut page),
            None => review.view(&mut page),
        }
        let mut band = [0u16; WIDTH * BAND_ROWS];
        for y0 in (0..HEIGHT).step_by(BAND_ROWS) {
            let rows = BAND_ROWS.min(HEIGHT - y0);
            let band = &mut band[..rows * WIDTH];
            draw_band(&page, y0, band);
            for p in band.iter() {
                self.hasher.update(p.to_le_bytes());
            }
        }
        self.screens += 1;
    }
}

/// The seed of an input's random walk: the same on the board.
fn seed(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = std::fs::read_to_string(&args[0]).expect("the inputs list");
    let root = std::path::PathBuf::from(args.get(1).map_or(".", String::as_str));
    for line in list.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split_whitespace();
        let (name, path) = (fields.next().unwrap(), fields.next().unwrap());
        let tx = std::fs::read(root.join(path)).expect(path);
        let text = match cardano_tx::describe(&tx) {
            Ok(text) if text.len() <= cardano_tx::REVIEW_MAX => text,
            _ => {
                println!("DRAW name={name} refused");
                continue;
            }
        };
        let mut bits = vec![0u8; review_model::state_bytes(text.len())];
        let mut s = Screens {
            hasher: Blake2b::new(),
            screens: 0,
        };
        every_scenario(
            &text,
            COLS,
            ROWS,
            &mut bits,
            seed(name),
            review_model::walk::BOARD,
            &mut Only::new(Scenario::Full, &mut s),
        )
        .expect("a decoder review is reviewable");
        println!(
            "DRAW name={name} grid={COLS}x{ROWS} screens={} digest={}",
            s.screens,
            hex::encode(s.hasher.finalize())
        );
    }
}
