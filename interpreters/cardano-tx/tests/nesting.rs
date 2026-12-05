//! Transactions nested deeper than `MAX_NESTING` levels are refused before
//! decoding, with a stated reason; at the limit they are reviewed as
//! before. Each input is the mainnet fixture `0a0f9d4c3b15` with one part
//! replaced, and each builder takes the depth of the whole transaction:
//! it puts the nested item under a known number of levels, which depends
//! on the CBOR form chosen.

mod common;

use cardano_tx::{conway_preview, MAX_NESTING};
use pallas_codec::minicbor::Decoder;
use serde_json::Value;
use signer_core::wasm_sandbox::{Sandbox, SandboxError};
use std::fs;
use std::path::PathBuf;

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

/// The review as JSON, or why it is refused.
fn describe(cbor: &[u8]) -> Result<Value, String> {
    cardano_tx::describe(cbor).map(|text| serde_json::from_str(&text).unwrap())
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

/// Where the fixture's inline datum is: the start of its datum option
/// entry (the key 2) and the end of its tag-24 byte string.
fn datum_entry(tx: &[u8]) -> (usize, usize) {
    // key 2, datum option [1, 24(bytes)]: 02 82 01 d8 18, then the bytes.
    let key = tx
        .windows(5)
        .position(|w| w == [0x02, 0x82, 0x01, 0xd8, 0x18])
        .unwrap();
    let mut d = Decoder::new(&tx[key + 5..]);
    d.bytes().unwrap();
    (key, key + 5 + d.position())
}

/// The fixture with its inline datum's bytes replaced by `datum`, under
/// six levels: transaction, body, outputs, output, datum option, tag 24.
fn with_inline_datum(datum: &[u8]) -> Vec<u8> {
    let tx = fixture();
    let (key, end) = datum_entry(&tx);
    let entry = [
        &[0x02, 0x82, 0x01, 0xd8, 0x18],
        &header(2, datum.len())[..],
        datum,
    ]
    .concat();
    [&tx[..key], &entry, &tx[end..]].concat()
}

/// An inline datum of `shape` making the transaction `whole` levels deep.
fn inline_datum_tx(shape: Shape, whole: usize) -> Vec<u8> {
    with_inline_datum(&data(shape, whole - 6))
}

#[derive(Clone, Copy, Debug)]
enum MetadataForm {
    /// Alonzo onwards: `259({0: {label: metadatum}})`, four levels around.
    Tagged,
    /// Shelley: `{label: metadatum}`, two levels around.
    Map,
}

/// The fixture with its auxiliary data replaced by one metadatum of
/// `shape` under label 0, making the transaction `whole` levels deep.
fn metadatum_tx(form: MetadataForm, shape: Shape, whole: usize) -> Vec<u8> {
    let tx = fixture();
    let mut d = Decoder::new(&tx);
    assert_eq!(d.array().unwrap(), Some(4));
    for _ in 0..3 {
        d.skip().unwrap();
    }
    let at = d.position();
    let (around, prefix): (usize, &[u8]) = match form {
        MetadataForm::Tagged => (4, &[0xd9, 0x01, 0x03, 0xa1, 0x00, 0xa1, 0x00]),
        MetadataForm::Map => (2, &[0xa1, 0x00]),
    };
    [&tx[..at], prefix, &data(shape, whole - around)].concat()
}

/// A native script `levels` deep: `all [all [... k]]`, two levels per
/// `all`; the innermost is a key hash (one level) or, for an even depth,
/// an empty `all []` (two levels).
fn native_script(levels: usize) -> Vec<u8> {
    let alls = (levels - 1) / 2;
    let mut out = [0x82, 0x01, 0x81].repeat(alls);
    if levels.is_multiple_of(2) {
        out.extend([0x82, 0x01, 0x80]);
    } else {
        out.extend([0x82, 0x00, 0x58, 28]);
        out.extend([0x11; 28]);
    }
    out
}

#[derive(Clone, Copy, Debug)]
enum ScriptsForm {
    /// `{1: [script]}`: three levels around.
    List,
    /// `{1: 258([script])}`: four levels around.
    Set,
}

/// The fixture with its witness set replaced by one native script, making
/// the transaction `whole` levels deep.
fn witness_script_tx(form: ScriptsForm, whole: usize) -> Vec<u8> {
    let tx = fixture();
    let mut d = Decoder::new(&tx);
    d.array().unwrap();
    d.skip().unwrap();
    let at = d.position();
    d.skip().unwrap();
    let end = d.position();
    let (around, prefix): (usize, &[u8]) = match form {
        ScriptsForm::List => (3, &[0xa1, 0x01, 0x81]),
        ScriptsForm::Set => (4, &[0xa1, 0x01, 0xd9, 0x01, 0x02, 0x81]),
    };
    let witnesses = [prefix, &native_script(whole - around)].concat();
    [&tx[..at], &witnesses, &tx[end..]].concat()
}

/// The fixture with its inline datum replaced by a reference script,
/// `3: 24(<<[0, native script]>>)`: six levels around the native script
/// (transaction, body, outputs, output, tag 24, the script's list).
fn reference_script_tx(whole: usize) -> Vec<u8> {
    let tx = fixture();
    let (key, end) = datum_entry(&tx);
    let script = [&[0x82, 0x00][..], &native_script(whole - 6)].concat();
    let entry = [&[0x03, 0xd8, 0x18], &header(2, script.len())[..], &script].concat();
    [&tx[..key], &entry, &tx[end..]].concat()
}

/// `tx` with the tag on its first embedded CBOR string (an inline datum,
/// `82 01 d8 18`, or a reference script, `03 d8 18`) replaced by `tag`:
/// the decoder reads the string's content whatever the tag.
fn retagged(tx: &[u8], tag: &[u8]) -> Vec<u8> {
    let at = (0..tx.len())
        .find_map(|i| {
            let rest = &tx[i..];
            if rest.starts_with(&[0x82, 0x01, 0xd8, 0x18]) {
                Some(i + 2)
            } else if rest.starts_with(&[0x03, 0xd8, 0x18]) {
                Some(i + 1)
            } else {
                None
            }
        })
        .unwrap();
    [&tx[..at], tag, &tx[at + 2..]].concat()
}

/// Tags other than 24 on an embedded string, as the reviewer's inputs.
const OTHER_TAGS: [(&str, &[u8]); 3] = [("25", &[0xd8, 0x19]), ("0", &[0xc0]), ("2", &[0xc2])];

/// Transactions whose nesting sits inside embedded CBOR tagged other
/// than 24, all deeper than the limit.
fn retagged_deep_inputs() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for (tag, bytes) in OTHER_TAGS {
        let over = MAX_NESTING + 1;
        out.push((
            format!("datum of lists, 257, tag {tag}"),
            retagged(&inline_datum_tx(Shape::Lists, over), bytes),
        ));
        out.push((
            format!("reference script, 257, tag {tag}"),
            retagged(&reference_script_tx(over), bytes),
        ));
    }
    let tag_25 = OTHER_TAGS[0].1;
    for (what, name) in [
        ("datum, 4,541, tag 25", "deep-datum-6000.cbor"),
        ("datum, 14,925, tag 25", "deep-datum-16384.cbor"),
    ] {
        out.push((what.into(), retagged(&footprint_input(name), tag_25)));
    }
    out.push((
        "reference script, 10,001, tag 25".into(),
        retagged(&reference_script_tx(10_007), tag_25),
    ));
    out
}

fn assert_reviewed(tx: &[u8], what: &str) {
    describe(tx).unwrap_or_else(|e| panic!("{what}: review: {e}"));
    conway_preview(tx).unwrap_or_else(|e| panic!("{what}: Cardano preview: {e}"));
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
        let tx = inline_datum_tx(shape, MAX_NESTING);
        assert_reviewed(&tx, &format!("{shape:?} at 256"));
        let datum = data(shape, MAX_NESTING - 6);
        let shown: Vec<_> = describe(&tx).unwrap()["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o.get("inline_datum").cloned())
            .collect();
        assert_eq!(shown, [hex::encode(&datum)], "{shape:?}");
        assert_refused(
            &inline_datum_tx(shape, MAX_NESTING + 1),
            &format!("{shape:?} at 257"),
        );
    }
}

#[test]
fn a_metadatum_at_the_limit_is_reviewed_and_one_over_is_refused() {
    for form in [MetadataForm::Tagged, MetadataForm::Map] {
        for shape in [Shape::Lists, Shape::Maps] {
            let what = format!("{form:?} {shape:?}");
            assert_reviewed(
                &metadatum_tx(form, shape, MAX_NESTING),
                &format!("{what} at 256"),
            );
            assert_refused(
                &metadatum_tx(form, shape, MAX_NESTING + 1),
                &format!("{what} at 257"),
            );
        }
    }
}

#[test]
fn a_native_script_at_the_limit_is_reviewed_and_one_over_is_refused() {
    for form in [ScriptsForm::List, ScriptsForm::Set] {
        assert_reviewed(
            &witness_script_tx(form, MAX_NESTING),
            &format!("{form:?} at 256"),
        );
        assert_refused(
            &witness_script_tx(form, MAX_NESTING + 1),
            &format!("{form:?} at 257"),
        );
    }
}

#[test]
fn a_reference_script_inside_tag_24_counts_like_the_rest() {
    assert_reviewed(&reference_script_tx(MAX_NESTING), "at 256");
    assert_refused(&reference_script_tx(MAX_NESTING + 1), "at 257");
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
    let tx = witness_script_tx(ScriptsForm::List, 10_004);
    assert!(tx.len() > 16_000);
    assert_refused(&tx, "10,001-level script");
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
fn depth_reached_before_the_input_is_cut_off_is_refused_before_decoding() {
    // The transaction ends inside the metadatum's lists, past the 257th
    // level: the decoder would fail on the missing bytes; the check
    // refuses first.
    let tx = metadatum_tx(MetadataForm::Tagged, Shape::Lists, MAX_NESTING + 1);
    assert_refused(&tx[..tx.len() - 1], "cut after the 257th level");
    // Cut before the 257th level, the decoder's own error stands.
    let cut = &tx[..tx.len() - 3];
    assert!(describe(cut)
        .unwrap_err()
        .starts_with("not a Cardano transaction"));
}

#[test]
fn depth_reached_inside_malformed_embedded_cbor_is_refused_before_decoding() {
    // An inline datum of 251 opening lists and nothing else: not a datum,
    // but its 251st list is the transaction's 257th level.
    assert_refused(&with_inline_datum(&[0x81; 251]), "251 open lists");
    // 250 open lists stay within the limit and are left to the decoder.
    let error = describe(&with_inline_datum(&[0x81; 250])).unwrap_err();
    assert_ne!(error, refusal());
}

#[test]
fn embedded_cbor_under_any_tag_counts_like_tag_24() {
    // Within the limit, a tag other than 24 is refused by the grammar: the
    // ledger reads a datum or a reference script only under tag 24.
    for (tag, bytes) in OTHER_TAGS {
        for (what, tx) in [
            (
                "datum",
                retagged(&inline_datum_tx(Shape::Lists, MAX_NESTING), bytes),
            ),
            (
                "reference script",
                retagged(&reference_script_tx(MAX_NESTING), bytes),
            ),
        ] {
            let reason = describe(&tx).unwrap_err();
            assert!(
                reason.contains("a datum or script is not wrapped in tag 24"),
                "{what} at 256, tag {tag}: {reason}"
            );
        }
    }
    // One over the limit, the nesting check refuses first, as before.
    for (what, tx) in retagged_deep_inputs() {
        assert_refused(&tx, &what);
    }
}

#[derive(Clone, Copy, Debug)]
enum WitnessForm {
    /// `{4: 258([datum])}`: four levels around the datum.
    DatumSet,
    /// `{4: [datum]}`: three levels around.
    DatumList,
    /// `{5: {[0, 0]: [redeemer, [0, 0]]}}` (Conway): four levels around.
    RedeemerMap,
    /// `{5: [[0, 0, redeemer, [0, 0]]]}`: four levels around.
    RedeemerList,
}

/// The fixture with its witness set replaced by one datum or redeemer of
/// lists, making the transaction `whole` levels deep.
fn witness_data_tx(form: WitnessForm, whole: usize) -> Vec<u8> {
    let tx = fixture();
    let mut d = Decoder::new(&tx);
    d.array().unwrap();
    d.skip().unwrap();
    let at = d.position();
    d.skip().unwrap();
    let end = d.position();
    let units: &[u8] = &[0x82, 0x00, 0x00];
    let witnesses = match form {
        WitnessForm::DatumSet => [
            &[0xa1, 0x04, 0xd9, 0x01, 0x02, 0x81][..],
            &data(Shape::Lists, whole - 4),
        ]
        .concat(),
        WitnessForm::DatumList => {
            [&[0xa1, 0x04, 0x81][..], &data(Shape::Lists, whole - 3)].concat()
        }
        WitnessForm::RedeemerMap => [
            &[0xa1, 0x05, 0xa1, 0x82, 0x00, 0x00, 0x82][..],
            &data(Shape::Lists, whole - 4),
            units,
        ]
        .concat(),
        WitnessForm::RedeemerList => [
            &[0xa1, 0x05, 0x81, 0x84, 0x00, 0x00][..],
            &data(Shape::Lists, whole - 4),
            units,
        ]
        .concat(),
    };
    [&tx[..at], &witnesses, &tx[end..]].concat()
}

#[test]
fn witness_datums_and_redeemers_at_the_limit_are_reviewed_and_one_over_is_refused() {
    for form in [
        WitnessForm::DatumSet,
        WitnessForm::DatumList,
        WitnessForm::RedeemerMap,
        WitnessForm::RedeemerList,
    ] {
        assert_reviewed(
            &witness_data_tx(form, MAX_NESTING),
            &format!("{form:?} at 256"),
        );
        assert_refused(
            &witness_data_tx(form, MAX_NESTING + 1),
            &format!("{form:?} at 257"),
        );
    }
}

#[test]
fn the_wasm_path_refuses_embedded_cbor_under_any_tag() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&common::module()).unwrap();
    for (what, tx) in retagged_deep_inputs() {
        match module.interpret(&tx) {
            Err(SandboxError::Refused(reason)) => assert_eq!(reason, refusal(), "{what}"),
            other => panic!("{what}: expected the refusal, got {other:?}"),
        }
    }
}

#[test]
fn the_wasm_path_reviews_and_refuses_the_same_transactions_for_the_same_reason() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&common::module()).unwrap();

    let at_limit = inline_datum_tx(Shape::Lists, MAX_NESTING);
    let json = module.interpret(&at_limit).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&json).unwrap(),
        describe(&at_limit).unwrap()
    );

    let over = MAX_NESTING + 1;
    let refused = [
        ("datum of lists, 257", inline_datum_tx(Shape::Lists, over)),
        ("datum of maps, 257", inline_datum_tx(Shape::Maps, over)),
        (
            "datum of constructors, 257",
            inline_datum_tx(Shape::Constructors, over),
        ),
        (
            "metadatum, 257",
            metadatum_tx(MetadataForm::Tagged, Shape::Maps, over),
        ),
        (
            "native script, 257",
            witness_script_tx(ScriptsForm::Set, over),
        ),
        ("reference script, 257", reference_script_tx(over)),
        (
            "native script, 10,001",
            witness_script_tx(ScriptsForm::List, 10_004),
        ),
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
