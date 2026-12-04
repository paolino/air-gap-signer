//! Build a transaction of exactly the protocol's maximum size from a real
//! one, to measure the decoder at its largest input.
//!
//! `size-limit-tx <base.cbor> <out.cbor> <size>` repeats the base
//! transaction's outputs, in order and cyclically, for as long as they
//! fit, then adds one output carrying native assets whose number and last
//! name length make the whole transaction exactly `<size>` bytes. The
//! result decodes like any Conway transaction, but it is synthetic: its
//! body differs from the one the witnesses signed, so the ledger would
//! reject it. The decoder does not check witnesses.

use ciborium::Value;
use std::{env, fs, process};

/// Room kept for the closing output: an address, ADA and a few assets.
const FILLER_ROOM: usize = 300;
/// Longest asset name the ledger allows.
const MAX_NAME: usize = 32;

fn encode(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::into_writer(v, &mut out).expect("encodable");
    out
}

fn outputs(tx: &mut Value) -> &mut Vec<Value> {
    let Value::Array(parts) = tx else {
        panic!("a transaction is an array")
    };
    let Value::Map(body) = &mut parts[0] else {
        panic!("a transaction body is a map")
    };
    let (_, outs) = body
        .iter_mut()
        .find(|(k, _)| *k == Value::Integer(1.into()))
        .expect("a body has outputs");
    let Value::Array(outs) = outs else {
        panic!("outputs are an array")
    };
    outs
}

fn address(output: &Value) -> Value {
    match output {
        Value::Map(fields) => fields[0].1.clone(),
        Value::Array(fields) => fields[0].clone(),
        _ => panic!("unknown output shape"),
    }
}

/// An output to `address` holding 1 ADA and `count` assets of one policy,
/// one unit each: all names `MAX_NAME` bytes long except the last, which
/// is `last` bytes long and has `last_units` units (1 or 1000 change the
/// encoded size by two bytes, which closes the gaps name lengths leave).
fn filler(address: &Value, count: usize, last: usize, last_units: u64) -> Value {
    let policy = Value::Bytes((0u8..28).collect());
    let names = (0..count)
        .map(|i| {
            let (len, units) = if i + 1 == count {
                (last, last_units)
            } else {
                (MAX_NAME, 1)
            };
            let mut name = format!("{i:04}size-limit-filler-asset-name").into_bytes();
            name.resize(len, b'.');
            (Value::Bytes(name), Value::Integer(units.into()))
        })
        .collect();
    let value = Value::Array(vec![
        Value::Integer(1_000_000.into()),
        Value::Map(vec![(policy, Value::Map(names))]),
    ]);
    Value::Map(vec![
        (Value::Integer(0.into()), address.clone()),
        (Value::Integer(1.into()), value),
    ])
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [base, out, size] = args.as_slice() else {
        eprintln!("usage: size-limit-tx <base.cbor> <out.cbor> <size>");
        process::exit(2);
    };
    let target: usize = size.parse().expect("a size in bytes");
    let mut tx: Value =
        ciborium::from_reader(&fs::read(base).expect("readable")[..]).expect("CBOR transaction");
    let originals = outputs(&mut tx).clone();
    let to = address(&originals[0]);

    let mut copies = 0;
    loop {
        let next = originals[copies % originals.len()].clone();
        outputs(&mut tx).push(next);
        if encode(&tx).len() + FILLER_ROOM > target {
            outputs(&mut tx).pop();
            break;
        }
        copies += 1;
    }

    // The 4-digit index keeps names distinct, so names are 4..=32 bytes.
    for count in 1..=64 {
        for (last, units) in (4..=MAX_NAME).flat_map(|n| [(n, 1), (n, 1000)]) {
            outputs(&mut tx).push(filler(&to, count, last, units));
            let bytes = encode(&tx);
            if bytes.len() == target {
                fs::write(out, &bytes).expect("writable");
                println!(
                    "{out}: {} bytes, {} outputs ({} from the base, {copies} repeated, 1 closing output with {count} assets, last name {last} bytes with {units} units)",
                    bytes.len(),
                    outputs(&mut tx).len(),
                    originals.len(),
                );
                return;
            }
            outputs(&mut tx).pop();
        }
    }
    eprintln!("no exact fill found");
    process::exit(1);
}
