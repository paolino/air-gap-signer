//! The review JSON the Raspberry Pi shows, byte for byte: each transaction
//! is decoded by the built `cardano_tx.wasm` inside the signer's own
//! sandbox (`signer_core::wasm_sandbox`), the same call the Pi makes.
//!
//! `pi-review-json <cardano_tx.wasm> <tx.cbor>...` prints, per file,
//! `JSON name=<file stem> <json>` or `REFUSED name=<file stem> <reason>`,
//! in the format the firmware prints over RTT so the two can be compared
//! with `diff`. The reason is the one the module states; a refusal without
//! one (the sandbox's own limits) prints none.

use signer_core::wasm_sandbox::{Sandbox, SandboxError};
use std::path::Path;
use std::{env, fs, process};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some((wasm, txs)) = args.split_first() else {
        eprintln!("usage: pi-review-json <cardano_tx.wasm> <tx.cbor>...");
        process::exit(2);
    };
    let wasm = fs::read(wasm).expect("readable WASM module");
    let sandbox = Sandbox::new().expect("sandbox");
    // Each call to `interpret` instantiates the module afresh, as on the Pi.
    let module = sandbox.load_module(&wasm).expect("loadable module");
    for path in txs {
        let name = Path::new(path).file_stem().unwrap().to_string_lossy();
        let cbor = fs::read(path).expect("readable transaction");
        match module.interpret(&cbor) {
            Ok(json) => println!("JSON name={name} {json}"),
            Err(SandboxError::Refused(reason)) => println!("REFUSED name={name} {reason}"),
            Err(e) => {
                eprintln!("{name}: {e:?}");
                println!("REFUSED name={name}");
            }
        }
    }
}
