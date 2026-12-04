//! The review JSON the Raspberry Pi shows, byte for byte: each transaction
//! is decoded by the built `cardano_tx.wasm` inside the signer's own
//! sandbox (`signer_core::wasm_sandbox`), the same call the Pi makes.
//!
//! `pi-review-json <cardano_tx.wasm> <tx.cbor>...` prints, per file,
//! `JSON name=<file stem> <json>` or `REFUSED name=<file stem>`, in the
//! format the firmware prints over RTT so the two can be compared with
//! `diff`.

use signer_core::wasm_sandbox::Sandbox;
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
    for path in txs {
        let name = Path::new(path).file_stem().unwrap().to_string_lossy();
        let cbor = fs::read(path).expect("readable transaction");
        let module = sandbox.load_module(&wasm).expect("loadable module");
        match module.interpret(&cbor) {
            Ok(json) => println!("JSON name={name} {json}"),
            Err(e) => {
                // The reason goes to stderr: the Pi shows no reason either.
                eprintln!("{name}: {e:?}");
                println!("REFUSED name={name}");
            }
        }
    }
}
