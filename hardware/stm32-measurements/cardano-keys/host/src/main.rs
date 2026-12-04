//! Print the known-answer lines on the development machine.
//!
//! Usage: `cardano-keys-host <transaction id, 64 hex digits>`

fn main() {
    let txid = std::env::args().nth(1).expect("transaction id in hex");
    let msg = hex::decode(txid.trim()).expect("hex transaction id");
    let mut out = String::new();
    cardano_key_core::vectors::report(&mut out, &msg).expect("report");
    print!("{out}");
}
