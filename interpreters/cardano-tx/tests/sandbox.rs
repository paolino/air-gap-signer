//! The built module, run inside the signer's sandbox, says the same as
//! `describe` on the host — and refuses what is not a transaction.

mod common;

use common::module;
use signer_core::wasm_sandbox::{Sandbox, SandboxError, REFUSAL_REASON_MAX};
use std::fs;
use std::path::PathBuf;

#[test]
fn the_sandboxed_module_matches_the_host_decoding() {
    let sandbox = Sandbox::new().unwrap();
    let wasm = module();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for entry in fs::read_dir(dir).unwrap().flatten() {
        if entry.path().extension().is_none_or(|x| x != "cbor") {
            continue;
        }
        let cbor = fs::read(entry.path()).unwrap();
        let json = sandbox
            .load_module(&wasm)
            .unwrap()
            .interpret(&cbor)
            .unwrap();
        let sandboxed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            sandboxed,
            serde_json::from_str::<serde_json::Value>(&cardano_tx::describe(&cbor).unwrap())
                .unwrap(),
            "{:?}",
            entry.path()
        );
    }
}

#[test]
fn the_sandboxed_module_refuses_garbage() {
    let sandbox = Sandbox::new().unwrap();
    let wasm = module();
    assert!(sandbox
        .load_module(&wasm)
        .unwrap()
        .interpret(b"not a transaction")
        .is_err());
}

#[test]
fn the_sandboxed_module_states_the_host_reason_for_a_refusal() {
    let sandbox = Sandbox::new().unwrap();
    let wasm = module();
    let garbage = b"not a transaction";
    let host = cardano_tx::describe(garbage).unwrap_err();
    match sandbox.load_module(&wasm).unwrap().interpret(garbage) {
        Err(SandboxError::Refused(reason)) => assert_eq!(reason, host),
        other => panic!("expected the refusal {host:?}, got {other:?}"),
    }
}

/// Refusal reasons are short (a fixed text and a byte position), so the
/// module states the host's reason whole. Payloads over the size limit
/// reach `interpret` through `alloc` like any other, and are refused for
/// their size, as on the board.
#[test]
fn every_refusal_states_the_host_reason_whole() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&module()).unwrap();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let fixture = fs::read(dir.join("0a0f9d4c3b15.cbor")).unwrap();
    let mut inputs = vec![vec![b'x'; 4000], vec![0x80; 16_385], vec![0; 100_000]];
    inputs.extend(
        (0..fixture.len())
            .step_by(97)
            .map(|n| fixture[..n].to_vec()),
    );
    for tx in &inputs {
        let host = cardano_tx::describe(tx).unwrap_err();
        assert!(host.len() <= REFUSAL_REASON_MAX, "{host}");
        match module.interpret(tx) {
            Err(SandboxError::Refused(reason)) => assert_eq!(reason, host, "{} bytes", tx.len()),
            other => panic!("expected the refusal {host:?}, got {other:?}"),
        }
    }
    assert_eq!(
        cardano_tx::describe(&inputs[2]).unwrap_err(),
        "the transaction is longer than 16384 bytes"
    );
}

#[path = "cases/mod.rs"]
mod cases;

/// The costliest valid transaction found for the Pi's fuel: the largest
/// review per byte (the mint and the outputs at the compact limit, names
/// in no order, each to be escaped), 16,383 bytes. The Pi must show it as
/// the board does, within the sandbox's fuel.
#[test]
fn the_costliest_valid_transaction_found_is_reviewed_within_the_fuel() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&module()).unwrap();
    let tx = cases::largest_review_tx();
    let host = cardano_tx::describe(&tx).unwrap();
    assert_eq!(module.interpret(&tx).unwrap(), host);
}

/// The inputs built to find the decoder's costliest shapes
/// (`firmware/stm32-decoder/inputs/fuel-attack-*`): the Pi path gives the
/// host's review or refusal for each, within its fuel.
#[test]
fn every_fuel_attack_input_gets_the_host_answer() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&module()).unwrap();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../firmware/stm32-decoder/inputs");
    let mut seen = 0;
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("fuel-attack-") {
            continue;
        }
        seen += 1;
        let tx = fs::read(entry.path()).unwrap();
        match (cardano_tx::describe(&tx), module.interpret(&tx)) {
            (Ok(host), Ok(pi)) => assert_eq!(pi, host, "{name}"),
            (Err(host), Err(SandboxError::Refused(pi))) => assert_eq!(pi, host, "{name}"),
            (host, pi) => panic!("{name}: host {host:?}, Pi {pi:?}"),
        }
    }
    assert_eq!(seen, 24);
}

/// The shapes the fuel bound measures sorting on, the costliest found
/// among them (2-byte names with 2-byte length headers) included: the Pi
/// path gives the host's review within its fuel.
#[test]
fn every_sort_shape_is_reviewed_within_the_fuel() {
    let sandbox = Sandbox::new().unwrap();
    let module = sandbox.load_module(&module()).unwrap();
    for (w, l) in [(1, 1), (1, 2), (2, 2), (3, 2), (9, 2), (2, 32), (9, 32)] {
        let tx = cases::sort_shape_tx(w, l);
        assert_eq!(
            module.interpret(&tx).unwrap(),
            cardano_tx::describe(&tx).unwrap(),
            "h{w} l{l}"
        );
    }
}
