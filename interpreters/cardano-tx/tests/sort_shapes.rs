//! The shapes the fuel bound measures sorting on: asset names of each
//! length and length-header width, filling 16,384 bytes
//! (`cases::sort_shape_tx`). `SHAPES=<dir> cargo test --test sort_shapes
//! -- --ignored` writes them, for `wasm-fuel` and `sort-count`.

mod cases;

/// Every (header width, name length) the bound's table lists.
pub const SHAPES: [(usize, usize); 12] = [
    (1, 1),
    (1, 2),
    (2, 2),
    (3, 2),
    (5, 2),
    (9, 2),
    (1, 4),
    (1, 8),
    (1, 16),
    (2, 24),
    (2, 32),
    (9, 32),
];

#[test]
#[ignore]
fn write_sort_shapes() {
    let dir = std::env::var("SHAPES").expect("SHAPES");
    for (w, l) in SHAPES {
        let t = cases::sort_shape_tx(w, l);
        std::fs::write(format!("{dir}/shape-h{w}-l{l}.cbor"), &t).unwrap();
    }
}

#[test]
fn every_shape_fills_the_size_limit_and_is_reviewed() {
    for (w, l) in SHAPES {
        let t = cases::sort_shape_tx(w, l);
        assert!(
            t.len() > cardano_tx::MAX_TX_BYTES - 32,
            "h{w} l{l}: {}",
            t.len()
        );
        cardano_tx::describe(&t).unwrap_or_else(|e| panic!("h{w} l{l}: {e}"));
    }
}
