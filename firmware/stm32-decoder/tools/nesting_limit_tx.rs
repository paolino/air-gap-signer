//! Transactions nested exactly 256 levels deep (the limit, reviewed) or
//! 257 (one over, refused), at the places the decoder tests put them
//! (`interpreters/cardano-tx/tests/nesting.rs`), built the same way from
//! the mainnet fixture `0a0f9d4c3b15`: the depth given is the whole
//! transaction's, counted as the decoder's nesting check counts it.
//!
//! - `witness-datum <depth>`: the witness set replaced by `{4: 258([datum])}`,
//!   a datum of lists, four levels around it;
//! - `redeemer <depth>`: the witness set replaced by
//!   `{5: {[0, 0]: [redeemer, [0, 0]]}}` (Conway), four levels around;
//! - `reference-script <depth> [tag]`: the inline datum replaced by a
//!   reference script `3: 24(<<[0, native script]>>)`, six levels around;
//! - `inline-datum <depth> [tag]`: the inline datum's bytes replaced by
//!   lists, six levels around.
//!
//! `tag` (25 or 0) replaces the tag 24 on the embedded CBOR, which the
//! decoder reads whatever the tag.
//!
//!   rustc -O --edition 2021 nesting_limit_tx.rs
//!   ./nesting_limit_tx witness-datum 256 <fixture.cbor> out.cbor
//!
//! The results are synthetic: the witnesses no longer match the body.

use std::{env, fs, process};

/// CBOR header of major type `major` with argument `n`.
fn header(major: u8, n: usize) -> Vec<u8> {
    let m = major << 5;
    match n {
        0..=23 => vec![m | n as u8],
        24..=0xff => vec![m | 24, n as u8],
        0x100..=0xffff => [vec![m | 25], (n as u16).to_be_bytes().to_vec()].concat(),
        _ => [vec![m | 26], (n as u32).to_be_bytes().to_vec()].concat(),
    }
}

/// The argument of the header at `pos`, and where the item's content starts.
fn argument(cbor: &[u8], pos: usize) -> (u64, usize) {
    let info = cbor[pos] & 0x1f;
    let width = match info {
        0..=23 => return (u64::from(info), pos + 1),
        24 => 1,
        25 => 2,
        26 => 4,
        27 => 8,
        _ => panic!("indefinite length at {pos}: not in the fixture"),
    };
    let n = cbor[pos + 1..pos + 1 + width]
        .iter()
        .fold(0u64, |n, b| n << 8 | u64::from(*b));
    (n, pos + 1 + width)
}

/// Where the item starting at `pos` ends.
fn skip(cbor: &[u8], pos: usize) -> usize {
    let (n, next) = argument(cbor, pos);
    match cbor[pos] >> 5 {
        0 | 1 | 7 => next,
        2 | 3 => next + n as usize,
        4 => (0..n).fold(next, |p, _| skip(cbor, p)),
        5 => (0..2 * n).fold(next, |p, _| skip(cbor, p)),
        6 => skip(cbor, next),
        _ => unreachable!(),
    }
}

/// Lists exactly `depth` levels deep around the integer 0.
fn lists(depth: usize) -> Vec<u8> {
    let mut out = vec![0x81; depth];
    out.push(0x00);
    out
}

/// A native script `levels` deep: `all [all [... k]]`, two levels per
/// `all`; the innermost is a key hash (one level) or, for an even depth,
/// an empty `all []` (two levels).
fn native_script(levels: usize) -> Vec<u8> {
    let mut out = [0x82, 0x01, 0x81].repeat((levels - 1) / 2);
    if levels % 2 == 0 {
        out.extend([0x82, 0x01, 0x80]);
    } else {
        out.extend([0x82, 0x00, 0x58, 28]);
        out.extend([0x11; 28]);
    }
    out
}

/// The fixture with its witness set (the transaction's second item)
/// replaced by `witnesses`.
fn with_witnesses(tx: &[u8], witnesses: &[u8]) -> Vec<u8> {
    assert_eq!(tx[0], 0x84, "a transaction of four items");
    let at = skip(tx, 1);
    let end = skip(tx, at);
    [&tx[..at], witnesses, &tx[end..]].concat()
}

/// The fixture's inline datum entry, `02 82 01 d8 18 <bytes>`: where it
/// starts and ends.
fn datum_entry(tx: &[u8]) -> (usize, usize) {
    let key = tx
        .windows(5)
        .position(|w| w == [0x02, 0x82, 0x01, 0xd8, 0x18])
        .expect("the fixture has an inline datum");
    (key, skip(tx, key + 5))
}

/// The fixture with its inline datum entry replaced by `entry`.
fn with_datum_entry(tx: &[u8], entry: &[u8]) -> Vec<u8> {
    let (key, end) = datum_entry(tx);
    [&tx[..key], entry, &tx[end..]].concat()
}

/// A tag header: 24 and 25 take one more byte, 0 to 23 none.
fn tag(t: u8) -> Vec<u8> {
    header(6, t.into())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let usage = || -> ! {
        eprintln!(
            "usage: nesting_limit_tx <witness-datum|redeemer|reference-script|inline-datum> <depth> <fixture.cbor> <out.cbor> [tag=t]"
        );
        process::exit(2)
    };
    let (kind, depth, fixture, out, t) = match args.as_slice() {
        [k, d, f, o] => (k, d, f, o, 24),
        [k, d, f, o, t] => match t.strip_prefix("tag=").and_then(|t| t.parse().ok()) {
            Some(t) => (k, d, f, o, t),
            None => usage(),
        },
        _ => usage(),
    };
    let whole: usize = depth.parse().unwrap_or_else(|_| usage());
    let tx = fs::read(fixture).expect("readable fixture");
    let bytes = match kind.as_str() {
        "witness-datum" => with_witnesses(
            &tx,
            &[&[0xa1, 0x04, 0xd9, 0x01, 0x02, 0x81][..], &lists(whole - 4)].concat(),
        ),
        "redeemer" => with_witnesses(
            &tx,
            &[
                &[0xa1, 0x05, 0xa1, 0x82, 0x00, 0x00, 0x82][..],
                &lists(whole - 4),
                &[0x82, 0x00, 0x00],
            ]
            .concat(),
        ),
        "reference-script" => {
            let script = [&[0x82, 0x00][..], &native_script(whole - 6)].concat();
            let entry = [&[0x03][..], &tag(t), &header(2, script.len()), &script].concat();
            with_datum_entry(&tx, &entry)
        }
        "inline-datum" => {
            let datum = lists(whole - 6);
            let entry = [&[0x02, 0x82, 0x01][..], &tag(t), &header(2, datum.len()), &datum].concat();
            with_datum_entry(&tx, &entry)
        }
        _ => usage(),
    };
    fs::write(out, &bytes).expect("writable");
    println!("{out}: {} bytes, {kind}, whole transaction {whole} levels, tag {t}", bytes.len());
}
