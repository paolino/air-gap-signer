//! Transactions made of many asset names, at most a given size, to measure
//! what asset names cost the firmware's decoder:
//!
//! - `colliding <name-bytes>`: one output, one policy, names of that many
//!   bytes whose review keys (the names' hex) all hash, on the STM32H573,
//!   to the same home slot and the same 7-bit tag, so each new key is
//!   compared with every key before it;
//! - `distinct <name-bytes>`: the same with names counting up, hashing
//!   anywhere: the same size and count, without the collisions;
//! - `most-assets`: as many assets as fit: one output, policies of 256
//!   one-byte names each (more than the ledger accepts in one output);
//! - `compact-limit`: as many assets as a transaction the ledger accepts
//!   can carry: outputs of 1,488 two-byte names each, the compact limit.
//!
//!   rustc -O --edition 2021 asset_names_tx.rs
//!   ./asset_names_tx colliding 5 16384 colliding.cbor
//!   ./asset_names_tx most-assets 16384 most.cbor
//!
//! Names of 4 or 5 bytes start with a byte that is not printable, so the
//! decoder shows them as plain hex.
//!
//! The hash model, from the firmware's `Cargo.lock` (serde_json 1.0.149
//! patched, indexmap 2.14.2, hashbrown 0.17.2) on a 32-bit target:
//! `String` hashes its bytes then `0xff` with FNV-1a 64; indexmap keeps
//! the hash as a `usize`, so its low 32 bits; hashbrown's home slot is
//! those bits masked by the table size, its tag bits 25 to 31. The low 32
//! bits of FNV-1a 64 evolve on their own: `h = (h ^ byte) * 0x1b3 mod 2^32`.

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::{env, fs, process};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
/// Every colliding key shares the low `SLOT_BITS` bits: the same home slot
/// in every table of up to 2^12 slots, enough for the 2,800 or so names
/// that fit 16,384 bytes (hashbrown holds at most 7/8 of its slots).
const SLOT_BITS: u32 = 12;
/// First bytes that are not printable ASCII: the name is shown as hex.
const UNPRINTABLE: [std::ops::RangeInclusive<u8>; 2] = [0x00..=0x1f, 0x7f..=0xff];

/// The hasher of `port/patches/serde_json.patch`, as written there.
struct Fnv1a(u64);

impl Hasher for Fnv1a {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ u64::from(*b)).wrapping_mul(FNV_PRIME);
        }
    }
}

/// The hash as indexmap and hashbrown see it on a 32-bit target, through
/// `Hash for String` as the map computes it.
fn slot_and_tag(key: &str) -> (u32, u32) {
    let mut h = Fnv1a(FNV_OFFSET);
    key.to_string().hash(&mut h);
    let h = h.finish() as u32;
    (h & ((1 << SLOT_BITS) - 1), h >> 25)
}

fn hex(name: &[u8]) -> String {
    name.iter().map(|b| format!("{b:02x}")).collect()
}

/// `count` names of `len` bytes (4 or 5) whose keys share one slot and tag.
/// The search runs on the low 32 bits alone, one byte of hex at a time;
/// `main` re-checks every name with the full hasher above.
fn names_colliding(len: usize, count: usize) -> Vec<Vec<u8>> {
    const PRIME32: u32 = FNV_PRIME as u32;
    let step = |h: u32, c: u8| (h ^ u32::from(c)).wrapping_mul(PRIME32);
    let byte = |h: u32, b: u8| {
        let digits = b"0123456789abcdef";
        step(step(h, digits[usize::from(b >> 4)]), digits[usize::from(b & 15)])
    };
    let low = |h: u32| (h & ((1 << SLOT_BITS) - 1), h >> 25);
    let target = slot_and_tag(&hex(&vec![0; len]));
    let mut out = Vec::with_capacity(count);
    let firsts = UNPRINTABLE.iter().flat_map(|r| r.clone());
    for first in firsts {
        let h0 = byte(FNV_OFFSET as u32, first);
        let prefixes: Vec<(Vec<u8>, u32)> = if len == 5 {
            (0..=255u8).map(|z| (vec![first, z], byte(h0, z))).collect()
        } else {
            vec![(vec![first], h0)]
        };
        for (prefix, hp) in prefixes {
            for a in 0..=255u8 {
                let ha = byte(hp, a);
                for b in 0..=255u8 {
                    let hb = byte(ha, b);
                    for c in 0..=255u8 {
                        if low(step(byte(hb, c), 0xff)) == target {
                            let mut name = prefix.clone();
                            name.extend([a, b, c]);
                            out.push(name);
                            if out.len() == count {
                                return out;
                            }
                        }
                    }
                }
            }
        }
    }
    panic!("found only {} colliding names of {len} bytes", out.len())
}

/// `count` names of `len` bytes counting up from zero.
fn names_distinct(len: usize, count: usize) -> Vec<Vec<u8>> {
    (0..count as u64).map(|i| i.to_be_bytes()[8 - len..].to_vec()).collect()
}

/// CBOR head: major type and argument.
fn head(out: &mut Vec<u8>, major: u8, arg: u64) {
    let m = major << 5;
    match arg {
        0..=23 => out.push(m | arg as u8),
        24..=0xff => out.extend([m | 24, arg as u8]),
        0x100..=0xffff => {
            out.push(m | 25);
            out.extend((arg as u16).to_be_bytes());
        }
        _ => {
            out.push(m | 26);
            out.extend((arg as u32).to_be_bytes());
        }
    }
}

fn bytes(out: &mut Vec<u8>, b: &[u8]) {
    head(out, 2, b.len() as u64);
    out.extend(b);
}

/// `[body, {}, true, null]`, body `{0: [input], 1: [output], 2: fee}`, the
/// output `[address, [coin, {policy: {name: 1, ...}, ...}]]`.
fn transaction(policies: &[Vec<Vec<u8>>]) -> Vec<u8> {
    transaction_of(&[policies.to_vec()])
}

/// As `transaction`, with one output per entry of `outputs`.
fn transaction_of(outputs: &[Vec<Vec<Vec<u8>>>]) -> Vec<u8> {
    let mut t = Vec::new();
    head(&mut t, 4, 4);
    head(&mut t, 5, 3);
    head(&mut t, 0, 0);
    head(&mut t, 4, 1);
    head(&mut t, 4, 2);
    bytes(&mut t, &[0x11; 32]);
    head(&mut t, 0, 0);
    head(&mut t, 0, 1);
    head(&mut t, 4, outputs.len() as u64);
    for policies in outputs {
        head(&mut t, 4, 2);
        // Mainnet enterprise address: header 0x61, then a 28-byte key hash.
        let mut address = vec![0x61];
        address.extend([0x22; 28]);
        bytes(&mut t, &address);
        head(&mut t, 4, 2);
        head(&mut t, 0, 2_000_000);
        head(&mut t, 5, policies.len() as u64);
        for (i, names) in policies.iter().enumerate() {
            let mut policy = [0x33; 28];
            policy[0] ^= (i >> 8) as u8;
            policy[1] ^= i as u8;
            bytes(&mut t, &policy);
            head(&mut t, 5, names.len() as u64);
            for name in names {
                bytes(&mut t, name);
                head(&mut t, 0, 1);
            }
        }
    }
    head(&mut t, 0, 2);
    head(&mut t, 0, 200_000);
    head(&mut t, 5, 0);
    t.push(0xf5);
    t.push(0xf6);
    t
}

/// The most names of `len` bytes in one policy that keep the transaction
/// within `size`.
fn fit_one_policy(len: usize, size: usize) -> usize {
    let mut n = 1;
    while transaction(&[names_distinct(len, n + 1)]).len() <= size {
        n += 1;
    }
    n
}

/// Policies of 256 one-byte names, the last one partial, within `size`.
fn most_assets(size: usize) -> Vec<Vec<Vec<u8>>> {
    let mut assets = 1;
    let layout = |assets: usize| -> Vec<Vec<Vec<u8>>> {
        (0..assets.div_ceil(256))
            .map(|p| (0..(assets - p * 256).min(256)).map(|b| vec![b as u8]).collect())
            .collect()
    };
    while transaction(&layout(assets + 1)).len() <= size {
        assets += 1;
    }
    layout(assets)
}

/// The most names one output may hold under one policy: the ledger's
/// compact limit, 44 x names + 28 x policies <= 65,535.
const COMPACT_LIMIT: usize = 1488;

/// Outputs of one policy each, holding 1,488 two-byte names (the
/// compact limit), the last output fewer, within `size`: the most names a
/// transaction the ledger accepts can show.
fn compact_limit(size: usize) -> Vec<Vec<Vec<Vec<u8>>>> {
    let names = |n: usize| -> Vec<Vec<u8>> { (0..n).map(|i| vec![1 + (i >> 8) as u8, i as u8]).collect() };
    let layout = |total: usize| -> Vec<Vec<Vec<Vec<u8>>>> {
        (0..total.div_ceil(COMPACT_LIMIT))
            .map(|o| vec![names((total - o * COMPACT_LIMIT).min(COMPACT_LIMIT))])
            .collect()
    };
    let mut total = 1;
    while transaction_of(&layout(total + 1)).len() <= size {
        total += 1;
    }
    layout(total)
}

fn usage() -> ! {
    eprintln!("usage: asset_names_tx colliding|distinct <4|5> <size> <out.cbor>");
    eprintln!("       asset_names_tx most-assets|compact-limit <size> <out.cbor>");
    process::exit(2);
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let parse = |s: &str| s.parse::<usize>().unwrap_or_else(|_| usage());
    let (outputs, out) = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [shape @ ("colliding" | "distinct"), len, size, out] => {
            let len = parse(len);
            if !(4..=5).contains(&len) {
                usage();
            }
            let n = fit_one_policy(len, parse(size));
            let names = if shape == "colliding" {
                let names = names_colliding(len, n);
                // Check the claim rather than trust the search: one slot
                // and one tag for every key, and no name twice.
                let slots: BTreeSet<_> = names.iter().map(|c| slot_and_tag(&hex(c))).collect();
                let unique: BTreeSet<_> = names.iter().collect();
                assert_eq!(slots.len(), 1, "colliding keys spread over {} slots", slots.len());
                assert_eq!(unique.len(), n, "colliding names repeat");
                names
            } else {
                names_distinct(len, n)
            };
            (vec![vec![names]], out)
        }
        ["most-assets", size, out] => (vec![most_assets(parse(size))], out),
        ["compact-limit", size, out] => (compact_limit(parse(size)), out),
        _ => usage(),
    };
    let t = transaction_of(&outputs);
    fs::write(out, &t).expect("writable output");
    let names: usize = outputs.iter().flatten().map(Vec::len).sum();
    println!("{out}: bytes={} outputs={} names={names}", t.len(), outputs.len());
}
