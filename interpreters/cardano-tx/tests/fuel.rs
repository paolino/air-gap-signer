//! The Pi's sandbox counts every instruction of the module against one
//! budget. It must review every transaction it reviewed before the
//! nesting walk (`0d44d71`), unless one of the named refusals applies:
//! depth (issue 59), size, or a tag other than 24 around a datum or
//! script (the streaming decoder, issue 64). Fuel figures:
//! `docs/dev/stm32-decoder-footprint.md`, section Fuel, and
//! `docs/dev/streaming-decoder.md`.

mod common;

use pallas_codec::minicbor::Decoder;
use signer_core::wasm_sandbox::{Sandbox, SandboxError, SandboxModule};
use std::fs;
use std::path::PathBuf;

/// The corpus inputs the Pi's sandbox reviewed at `0d44d71`, before the
/// nesting walk: the `sandbox=reviewed` lines of `wasm-fuel` run on the
/// module built there (`987c7ad3…`) over every input of the three
/// directories. The others there ran out of fuel or are not transactions.
const REVIEWED_BEFORE_THE_WALK: [&str; 32] = [
    "firmware/stm32-decoder/inputs/colliding-5-byte-names-7998.cbor",
    "firmware/stm32-decoder/inputs/distinct-5-byte-names-7998.cbor",
    "firmware/stm32-decoder/inputs/over-size-16385.cbor",
    "firmware/stm32-decoder/inputs/inline-datum-256-tag-0.cbor",
    "firmware/stm32-decoder/inputs/inline-datum-256-tag-25.cbor",
    "firmware/stm32-decoder/inputs/redeemer-256.cbor",
    "firmware/stm32-decoder/inputs/redeemer-257.cbor",
    "firmware/stm32-decoder/inputs/reference-script-256.cbor",
    "firmware/stm32-decoder/inputs/reference-script-256-tag-25.cbor",
    "firmware/stm32-decoder/inputs/reference-script-257.cbor",
    "firmware/stm32-decoder/inputs/witness-datum-256.cbor",
    "firmware/stm32-decoder/inputs/witness-datum-257.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-2500.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-6000.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-6000-tag-25.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-250.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-251.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-251-tag-0.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-datum-levels-251-tag-25.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-metadata-2500.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-metadata-6000.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-metadata-levels-254.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-metadata-levels-255.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-native-levels-10001.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-native-levels-253.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-reference-levels-249-tag-25.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/deep-reference-levels-251-tag-25.cbor",
    "hardware/stm32-measurements/decoder-footprint/inputs/size-limit-16384.cbor",
    "interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor",
    "interpreters/cardano-tx/tests/fixtures/46581875a39e.cbor",
    "interpreters/cardano-tx/tests/fixtures/9d9da28fdba6.cbor",
    "interpreters/cardano-tx/tests/fixtures/f7f38dff538e.cbor",
];

fn repository_file(path: &str) -> Vec<u8> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The sandbox gives the host's review, byte for byte, or the host's
/// refusal when the host refuses for depth. Returns whether it reviewed.
fn same_as_host(module: &SandboxModule, tx: &[u8], what: &str) -> bool {
    match cardano_tx::describe(tx) {
        Ok(review) => {
            let json = module
                .interpret(tx)
                .unwrap_or_else(|e| panic!("{what}: the sandbox did not review it: {e:?}"));
            assert_eq!(json, review.to_string(), "{what}");
            true
        }
        Err(reason) => {
            // Only the named refusals may take a review away.
            let named = cardano_tx::check_nesting(tx).is_err()
                || cardano_tx::check_size(tx.len()).is_err()
                || reason.contains("a datum or script is not wrapped in tag 24");
            assert!(named, "{what}: refused for another reason: {reason}");
            match module.interpret(tx) {
                Err(SandboxError::Refused(refused)) => assert_eq!(refused, reason, "{what}"),
                other => panic!("{what}: expected the refusal {reason:?}, got {other:?}"),
            }
            false
        }
    }
}

#[test]
fn the_pi_reviews_what_it_reviewed_before_the_walk_unless_refused_for_a_named_reason() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&common::module()).unwrap();
    let reviewed = REVIEWED_BEFORE_THE_WALK
        .iter()
        .filter(|path| same_as_host(&module, &repository_file(path), path))
        .count();
    // 14 nest deeper than 256 levels (issue 59); 4 wrap a datum or a
    // reference script in a tag other than 24 (the two `inline-datum-256-tag-`,
    // `reference-script-256-tag-25`, `deep-reference-levels-249-tag-25`), and
    // one is over the size limit (issue 64).
    assert_eq!(reviewed, 13);
}

/// Fixture `46581875a39e` (no auxiliary data) given a metadatum under
/// label 0 that is a list of empty lists, `size` bytes in all.
fn metadata_of_empty_lists(size: usize) -> Vec<u8> {
    let base = repository_file("interpreters/cardano-tx/tests/fixtures/46581875a39e.cbor");
    let mut d = Decoder::new(&base);
    assert_eq!(d.array().unwrap(), Some(4));
    for _ in 0..3 {
        d.skip().unwrap();
    }
    let at = d.position();
    assert_eq!(&base[at..], [0xf6], "no auxiliary data");
    // {0: [* []]}, the list's length in two bytes.
    let lists = size - at - 5;
    let mut tx = base[..at].to_vec();
    tx.extend([0xa1, 0x00, 0x99]);
    tx.extend((lists as u16).to_be_bytes());
    tx.extend(std::iter::repeat_n(0x80, lists));
    assert_eq!(tx.len(), size);
    tx
}

/// Empty lists are among the walk's costliest shapes (264 fuel a byte)
/// and among the decoder's cheapest: at 14,000 bytes the decoding alone
/// takes 9,938,370 fuel at `0d44d71`, and 13,475,368 with the walk.
#[test]
fn metadata_the_walk_costs_most_on_is_still_reviewed() {
    let tx = metadata_of_empty_lists(14_000);
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&common::module()).unwrap();
    assert!(same_as_host(
        &module,
        &tx,
        "metadata of empty lists, 14,000 bytes"
    ));
}
