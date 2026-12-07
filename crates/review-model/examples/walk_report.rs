//! The host's side of the board run: for each transaction of an inputs
//! list (`firmware/stm32-decoder/inputs.txt` format), the walks the board
//! runs, at the grids it runs them, printed as the board prints them but
//! for the board's own measurements: a digest of every screen of every
//! scenario, and the pages of the full walk when they total under 64 KiB.
//!
//!   cargo run --release -p review-model --example walk_report -- <list> [repository root]

use blake2::digest::consts::U32;
use blake2::{Blake2b, Digest};
use review_model::walk::{every_scenario, Ascii, Bytes, Only, Scenario, Transcript};

/// The grids walked: the Pi's and the kit's 21 x 11, which the board walks
/// too; 22 x 11, at which the board walked first; and 30 x 15, a kit font
/// of 8 x 16, on the host only.
const GRIDS: [(usize, usize); 3] = [(21, 11), (22, 11), (30, 15)];
const PAGES_MAX: usize = 64 * 1024;

struct Digest32 {
    hasher: Blake2b<U32>,
    bytes: usize,
}

impl Bytes for Digest32 {
    fn bytes(&mut self, b: &[u8]) {
        self.hasher.update(b);
        self.bytes += b.len();
    }
}

struct Lines(Vec<u8>);

impl Bytes for Lines {
    fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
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
                println!("WALK name={name} refused");
                continue;
            }
        };
        let mut bits = vec![0u8; review_model::state_bytes(text.len())];
        for (cols, rows) in GRIDS {
            let mut digest = Digest32 {
                hasher: Blake2b::new(),
                bytes: 0,
            };
            let tally = every_scenario(
                &text,
                cols,
                rows,
                &mut bits,
                seed(name),
                review_model::walk::BOARD,
                &mut Transcript { out: &mut digest },
            )
            .expect("a decoder review is reviewable");
            println!(
                "WALK name={name} grid={cols}x{rows} steps={} transcript_bytes={} random_stopped={} digest={}",
                tally.steps,
                digest.bytes,
                u8::from(tally.random_stopped),
                hex::encode(digest.hasher.finalize())
            );
            let mut pages = Lines(Vec::new());
            every_scenario(
                &text,
                cols,
                rows,
                &mut bits,
                seed(name),
                review_model::walk::BOARD,
                &mut Only::new(
                    Scenario::Full,
                    &mut Transcript {
                        out: &mut Ascii(&mut pages),
                    },
                ),
            )
            .expect("reviewable");
            if pages.0.len() < PAGES_MAX {
                println!("PAGES-START name={name} grid={cols}x{rows}");
                for line in String::from_utf8(pages.0).unwrap().lines() {
                    println!("P {line}");
                }
                println!("PAGES-END name={name} grid={cols}x{rows}");
            }
        }
    }
}
