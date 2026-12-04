//! Shared by the integration tests that run the built module.

/// The built `cardano_tx.wasm`, as the Raspberry Pi's sandbox runs it.
pub fn module() -> Vec<u8> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/wasm32-unknown-unknown/release/cardano_tx.wasm"
    );
    std::fs::read(path).expect("cardano_tx.wasm not found: run `just build-wasm` first")
}
