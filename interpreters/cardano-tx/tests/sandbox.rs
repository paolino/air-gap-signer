//! The built module, run inside the signer's sandbox, says the same as
//! `describe` on the host — and refuses what is not a transaction.

use signer_core::wasm_sandbox::{Sandbox, SandboxError, REFUSAL_REASON_MAX};
use std::fs;
use std::path::PathBuf;

fn module() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/wasm32-unknown-unknown/release/cardano_tx.wasm"
    );
    fs::read(path).expect("cardano_tx.wasm not found: run `just build-wasm` first")
}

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
            cardano_tx::describe(&cbor).unwrap(),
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

#[test]
fn a_long_reason_is_cut_to_what_the_sandbox_reads() {
    // The decoder's error for garbage quotes it in hex: 4,000 bytes of
    // garbage give a reason far over the sandbox's bound.
    let sandbox = Sandbox::new().unwrap();
    let wasm = module();
    let garbage = vec![b'x'; 4000];
    let host = cardano_tx::describe(&garbage).unwrap_err();
    assert!(host.len() > REFUSAL_REASON_MAX, "{}", host.len());
    match sandbox.load_module(&wasm).unwrap().interpret(&garbage) {
        Err(SandboxError::Refused(reason)) => {
            assert_eq!(reason.len(), REFUSAL_REASON_MAX);
            assert!(host.starts_with(&reason));
        }
        other => panic!("expected a refusal with the reason cut, got {other:?}"),
    }
}
