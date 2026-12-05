//! For each transaction file: its size, its review's size (0 when
//! refused), and the comparisons sorting made checking and writing it.
//! The fuel bound uses these counts (`docs/dev/streaming-decoder.md`,
//! Fuel); the WASM module makes the same comparisons on the same input.
//!
//! `cargo run --release -p cardano-tx --features count-sort --example sort-count -- <tx.cbor>...`

use cardano_tx::sort::COMPARISONS;
use std::sync::atomic::Ordering::Relaxed;

fn main() {
    for path in std::env::args().skip(1) {
        let cbor = std::fs::read(&path).expect("readable file");
        COMPARISONS.store(0, Relaxed);
        let review = cardano_tx::describe(&cbor).map_or(0, |r| r.len());
        let name = std::path::Path::new(&path)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        println!(
            "{name} {} {review} {}",
            cbor.len(),
            COMPARISONS.load(Relaxed)
        );
    }
}
