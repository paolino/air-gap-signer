//! Transactions nested deeper than `MAX_NESTING` levels are refused before
//! decoding, with a stated reason; at the limit they are reviewed as
//! before. Each input is the mainnet fixture `0a0f9d4c3b15` with one part
//! replaced, so the levels around the nested item are known:
//!
//! - inline datum: transaction, body, outputs, output, datum option, tag 24;
//! - metadatum: transaction, tag 259, auxiliary data, metadata map;
//! - native script: transaction, witness set, script list (tag 258 adds one).

mod common;

use cardano_tx::{conway_preview, describe, MAX_NESTING};
use pallas_codec::minicbor::Decoder;
use serde_json::Value;
use signer_core::wasm_sandbox::{Sandbox, SandboxError};
use std::fs;
use std::path::PathBuf;

const INLINE_DATUM_AROUND: usize = 6;
const METADATUM_AROUND: usize = 4;

fn fixture() -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/0a0f9d4c3b15.cbor");
    fs::read(path).unwrap()
}

/// A footprint input, built by `deep-nesting-tx` and measured on the board.
fn footprint_input(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../hardware/stm32-measurements/decoder-footprint/inputs")
        .join(name);
    fs::read(path).unwrap()
}

fn refusal() -> String {
    format!("the transaction nests deeper than {MAX_NESTING} levels")
}

#[derive(Clone, Copy, Debug)]
enum Shape {
    /// `[[...[0]...]]`
    Lists,
    /// `{0: {0: ... 0}}`
    Maps,
    /// Plutus constructors `121([121([... 0])])`: tag and list, two levels each.
    Constructors,
}

/// Data exactly `depth` levels deep, built from `shape` (topped up with
/// one list where a constructor's two levels overshoot).
fn data(shape: Shape, depth: usize) -> Vec<u8> {
    let (layer, levels): (&[u8], usize) = match shape {
        Shape::Lists => (&[0x81], 1),
        Shape::Maps => (&[0xa1, 0x00], 1),
        Shape::Constructors => (&[0xd8, 0x79, 0x81], 2),
    };
    let mut out = layer.repeat(depth / levels);
    out.extend(std::iter::repeat_n(0x81, depth % levels));
    out.push(0x00);
    out
}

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

/// The fixture with its first inline datum replaced by `datum`.
fn with_inline_datum(datum: &[u8]) -> Vec<u8> {
    let tx = fixture();
    // datum option [1, 24(bytes)]: 82 01 d8 18, then the byte string.
    let at = tx
        .windows(4)
        .position(|w| w == [0x82, 0x01, 0xd8, 0x18])
        .unwrap()
        + 4;
    let mut d = Decoder::new(&tx[at..]);
    let old = d.bytes().unwrap().len();
    let end = at + d.position();
    assert_eq!(
        end - old,
        at + header(2, old).len(),
        "one byte-string header"
    );
    [&tx[..at], &header(2, datum.len()), datum, &tx[end..]].concat()
}

/// The fixture with its auxiliary data replaced by `259({0: {0: metadatum}})`.
fn with_metadatum(metadatum: &[u8]) -> Vec<u8> {
    let tx = fixture();
    let mut d = Decoder::new(&tx);
    assert_eq!(d.array().unwrap(), Some(4));
    for _ in 0..3 {
        d.skip().unwrap();
    }
    let at = d.position();
    [
        &tx[..at],
        &[0xd9, 0x01, 0x03, 0xa1, 0x00, 0xa1, 0x00],
        metadatum,
    ]
    .concat()
}

/// The fixture with its witness set replaced by one native script,
/// `all` nested `alls` times around a key hash; with `as_set`, the script
/// list is tagged 258.
fn with_native_script(alls: usize, as_set: bool) -> Vec<u8> {
    let tx = fixture();
    let mut d = Decoder::new(&tx);
    d.array().unwrap();
    d.skip().unwrap();
    let at = d.position();
    d.skip().unwrap();
    let end = d.position();
    let mut witnesses = vec![0xa1, 0x01];
    if as_set {
        witnesses.extend([0xd9, 0x01, 0x02]);
    }
    witnesses.push(0x81);
    witnesses.extend([0x82, 0x01, 0x81].repeat(alls)); // [1, [script]]: all
    witnesses.extend([0x82, 0x00, 0x58, 28]); // [0, key hash]: pubkey
    witnesses.extend([0x11; 28]);
    [&tx[..at], &witnesses, &tx[end..]].concat()
}

fn assert_refused(tx: &[u8], what: &str) {
    assert_eq!(describe(tx).unwrap_err(), refusal(), "{what}: review");
    assert_eq!(
        conway_preview(tx).unwrap_err(),
        refusal(),
        "{what}: Cardano preview"
    );
}

#[test]
fn the_limit_is_256_levels() {
    assert_eq!(MAX_NESTING, 256);
}

#[test]
fn an_inline_datum_at_the_limit_is_reviewed_and_one_over_is_refused() {
    for shape in [Shape::Lists, Shape::Maps, Shape::Constructors] {
        let depth = MAX_NESTING - INLINE_DATUM_AROUND;
        let datum = data(shape, depth);
        let review = describe(&with_inline_datum(&datum))
            .unwrap_or_else(|e| panic!("{shape:?} at the limit: {e}"));
        let shown: Vec<_> = review["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o.get("inline_datum"))
            .collect();
        assert_eq!(shown, [&hex::encode(&datum)], "{shape:?}");
        assert_refused(
            &with_inline_datum(&data(shape, depth + 1)),
            &format!("{shape:?} one over"),
        );
    }
}

#[test]
fn a_metadatum_at_the_limit_is_reviewed_and_one_over_is_refused() {
    for shape in [Shape::Lists, Shape::Maps] {
        let depth = MAX_NESTING - METADATUM_AROUND;
        describe(&with_metadatum(&data(shape, depth)))
            .unwrap_or_else(|e| panic!("{shape:?} at the limit: {e}"));
        assert_refused(
            &with_metadatum(&data(shape, depth + 1)),
            &format!("{shape:?} one over"),
        );
    }
}

#[test]
fn a_native_script_at_the_limit_is_reviewed_and_one_over_is_refused() {
    // 3 levels around, 2 per `all`, 1 for the key hash: 126 alls is 256.
    describe(&with_native_script(126, false)).unwrap();
    assert_refused(&with_native_script(126, true), "257 levels");
}

#[test]
fn the_measured_deep_inputs_are_refused() {
    for name in [
        "deep-datum-6000.cbor",     // 4,541 levels
        "deep-datum-16384.cbor",    // 14,925 levels
        "deep-metadata-6000.cbor",  // 4,547 levels
        "deep-metadata-16384.cbor", // 14,931 levels
    ] {
        assert_eq!(
            describe(&footprint_input(name)).unwrap_err(),
            refusal(),
            "{name}"
        );
    }
}

#[test]
fn a_native_script_10001_levels_deep_is_refused() {
    let tx = with_native_script(5000, false);
    assert!(tx.len() > 16_000);
    assert_refused(&tx, "10,001 levels");
}

#[test]
fn inputs_the_board_reviewed_before_the_bound_are_now_refused() {
    // 1,041 and 1,047 levels: reviewed by both signers before the bound.
    for name in ["deep-datum-2500.cbor", "deep-metadata-2500.cbor"] {
        assert_eq!(
            describe(&footprint_input(name)).unwrap_err(),
            refusal(),
            "{name}"
        );
    }
}

#[test]
fn the_largest_well_formed_input_is_still_reviewed() {
    describe(&footprint_input("size-limit-16384.cbor")).unwrap();
}

#[test]
fn the_wasm_path_reviews_and_refuses_the_same_transactions_for_the_same_reason() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&common::module()).unwrap();

    let at_limit = with_inline_datum(&data(Shape::Lists, MAX_NESTING - INLINE_DATUM_AROUND));
    let json = module.interpret(&at_limit).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&json).unwrap(),
        describe(&at_limit).unwrap()
    );

    let over = |shape| with_inline_datum(&data(shape, MAX_NESTING - INLINE_DATUM_AROUND + 1));
    let refused = [
        ("datum of lists, 257", over(Shape::Lists)),
        ("datum of maps, 257", over(Shape::Maps)),
        ("datum of constructors, 257", over(Shape::Constructors)),
        (
            "metadatum, 257",
            with_metadatum(&data(Shape::Maps, MAX_NESTING - METADATUM_AROUND + 1)),
        ),
        ("native script, 257", with_native_script(126, true)),
        ("native script, 10,001", with_native_script(5000, false)),
        ("datum, 4,541", footprint_input("deep-datum-6000.cbor")),
        ("datum, 14,925", footprint_input("deep-datum-16384.cbor")),
        (
            "metadatum, 4,547",
            footprint_input("deep-metadata-6000.cbor"),
        ),
        (
            "metadatum, 14,931",
            footprint_input("deep-metadata-16384.cbor"),
        ),
    ];
    for (what, tx) in refused {
        match module.interpret(&tx) {
            Err(SandboxError::Refused(reason)) => assert_eq!(reason, refusal(), "{what}"),
            other => panic!("{what}: expected the refusal, got {other:?}"),
        }
    }
}
