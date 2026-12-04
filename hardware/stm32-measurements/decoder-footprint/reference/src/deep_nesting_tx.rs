//! Build a transaction whose only purpose is to nest deeply, to measure
//! the decoder on hostile input (the USB host is untrusted).
//!
//! `deep-nesting-tx <datum|metadata|native> <base.cbor> <out.cbor> <size | levels=d>`
//!
//! - `datum`: the base transaction's first output gets an inline datum
//!   that is a list nested `d` levels deep around the integer 0.
//! - `metadata`: the transaction gets auxiliary data whose metadatum under
//!   label 0 is a list nested `d` levels deep around the integer 0.
//! - `native`: the transaction's witness set becomes one native script
//!   `d` levels deep (`d` odd): `all [all [... key hash]]`, two levels per
//!   `all`.
//!
//! With `<size>`, `d` is the largest depth that makes the transaction
//! exactly `<size>` bytes; with `levels=d`, the depth is `d`. The whole
//! transaction nests deeper than `d` by the levels around the item: 6 for
//! the datum, 2 for the metadatum (a Shelley map), 3 for the native script.
//!
//! Like `size-limit-tx`, the result is synthetic: the witnesses no longer
//! match the body, and the body does not carry the auxiliary data hash.

use ciborium::Value;
use std::{env, fs, process};

fn encode(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::into_writer(v, &mut out).expect("encodable");
    out
}

/// CBOR for `[[[...[0]...]]]`, `depth` lists deep, written directly: the
/// CBOR library itself recurses and would overflow building it.
fn nested_list(depth: usize) -> Vec<u8> {
    let mut out = vec![0x81; depth];
    out.push(0x00);
    out
}

fn with_datum(base: &Value, depth: usize) -> Value {
    let mut tx = base.clone();
    let Value::Array(parts) = &mut tx else {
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
    let address = match &outs[0] {
        Value::Map(fields) => fields[0].1.clone(),
        Value::Array(fields) => fields[0].clone(),
        _ => panic!("unknown output shape"),
    };
    let datum = Value::Array(vec![
        Value::Integer(1.into()),
        Value::Tag(24, Box::new(Value::Bytes(nested_list(depth)))),
    ]);
    outs[0] = Value::Map(vec![
        (Value::Integer(0.into()), address),
        (Value::Integer(1.into()), Value::Integer(2_000_000.into())),
        (Value::Integer(2.into()), datum),
    ]);
    tx
}

/// The metadata is spliced in as raw bytes, for the same reason as
/// `nested_list`: a placeholder is encoded, then replaced.
fn with_metadata(base: &Value, depth: usize) -> Vec<u8> {
    const MARK: &[u8] = b"deep-nesting-mark"; // under 24 bytes: one-byte CBOR header
    let mut tx = base.clone();
    let Value::Array(parts) = &mut tx else {
        panic!("a transaction is an array")
    };
    parts[3] = Value::Map(vec![(
        Value::Integer(0.into()),
        Value::Bytes(MARK.to_vec()),
    )]);
    let bytes = encode(&tx);
    let mut encoded_mark = vec![0x40 | MARK.len() as u8];
    encoded_mark.extend_from_slice(MARK);
    let at = bytes
        .windows(encoded_mark.len())
        .position(|w| w == encoded_mark)
        .expect("placeholder present");
    let mut out = bytes[..at].to_vec();
    out.extend(nested_list(depth));
    out.extend_from_slice(&bytes[at + encoded_mark.len()..]);
    out
}

/// The witness set replaced by `{1: [script]}`, the script `depth` levels
/// deep, spliced in as raw bytes like the metadata.
fn with_native_script(base: &Value, depth: usize) -> Vec<u8> {
    const MARK: &[u8] = b"deep-native-mark";
    assert!(
        depth % 2 == 1,
        "a native script of all and a key hash has an odd depth"
    );
    let mut tx = base.clone();
    let Value::Array(parts) = &mut tx else {
        panic!("a transaction is an array")
    };
    parts[1] = Value::Map(vec![(
        Value::Integer(1.into()),
        Value::Array(vec![Value::Bytes(MARK.to_vec())]),
    )]);
    let bytes = encode(&tx);
    let mut encoded_mark = vec![0x40 | MARK.len() as u8];
    encoded_mark.extend_from_slice(MARK);
    let at = bytes
        .windows(encoded_mark.len())
        .position(|w| w == encoded_mark)
        .expect("placeholder present");
    let mut script = [0x82, 0x01, 0x81].repeat(depth / 2); // [1, [ ... ]]: all
    script.extend([0x82, 0x00, 0x58, 28]); // [0, key hash]
    script.extend([0x11; 28]);
    let mut out = bytes[..at].to_vec();
    out.extend(script);
    out.extend_from_slice(&bytes[at + encoded_mark.len()..]);
    out
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let [kind, base, out, size] = args.as_slice() else {
        eprintln!(
            "usage: deep-nesting-tx <datum|metadata|native> <base.cbor> <out.cbor> <size | levels=d>"
        );
        process::exit(2);
    };
    let base: Value =
        ciborium::from_reader(&fs::read(base).expect("readable")[..]).expect("CBOR transaction");
    let build = |depth| match kind.as_str() {
        "datum" => encode(&with_datum(&base, depth)),
        "metadata" => with_metadata(&base, depth),
        "native" => with_native_script(&base, depth),
        _ => {
            eprintln!("kind is datum, metadata or native");
            process::exit(2);
        }
    };
    let depth = match size.strip_prefix("levels=") {
        Some(levels) => levels.parse().expect("a number of levels"),
        None if kind == "native" => {
            eprintln!("native takes levels=d");
            process::exit(2);
        }
        None => {
            let target: usize = size.parse().expect("a size in bytes");
            // Each list is one byte, so start just above the depth that
            // fills the size and walk down.
            let start = (target + 8).saturating_sub(build(1).len());
            (1..=start)
                .rev()
                .find(|&d| build(d).len() == target)
                .unwrap_or_else(|| {
                    eprintln!("no depth gives exactly {target} bytes");
                    process::exit(1);
                })
        }
    };
    let bytes = build(depth);
    fs::write(out, &bytes).expect("writable");
    println!("{out}: {} bytes, {kind} nested {depth} levels", bytes.len());
}
