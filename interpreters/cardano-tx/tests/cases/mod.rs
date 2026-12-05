//! Transactions built by hand, one change each from a minimal one: the
//! rows of "What today's decoder accepts" in `docs/dev/streaming-decoder.md`
//! and the design reviewers' probes.

#![allow(dead_code)]

use pallas_codec::minicbor::data::Tag;
use pallas_codec::minicbor::Encoder;

type E<'a> = Encoder<&'a mut Vec<u8>>;

pub fn enc(f: impl FnOnce(&mut E)) -> Vec<u8> {
    let mut v = Vec::new();
    f(&mut Encoder::new(&mut v));
    v
}

pub const ENTERPRISE: [u8; 29] = {
    let mut a = [9u8; 29];
    a[0] = 0x61;
    a
};
const POLICY_A: [u8; 28] = [5; 28];
const POLICY_B: [u8; 28] = [6; 28];

/// A body entry: key and value already encoded together.
pub fn entry(key: u64, value: impl FnOnce(&mut E)) -> Vec<u8> {
    enc(|e| {
        e.u64(key).unwrap();
        value(e);
    })
}

pub fn input() -> Vec<u8> {
    entry(0, |e| {
        e.array(1)
            .unwrap()
            .array(2)
            .unwrap()
            .bytes(&[7; 32])
            .unwrap()
            .u8(0)
            .unwrap();
    })
}

/// Outputs: one per address, 2 ADA each, with `assets` (an encoded
/// multi-asset map) when not empty.
pub fn outputs(addresses: &[&[u8]], assets: &[u8]) -> Vec<u8> {
    entry(1, |e| {
        e.array(addresses.len() as u64).unwrap();
        for a in addresses {
            e.array(2).unwrap().bytes(a).unwrap();
            if assets.is_empty() {
                e.u64(2_000_000).unwrap();
            } else {
                e.array(2).unwrap().u64(2_000_000).unwrap();
                e.writer_mut().extend_from_slice(assets);
            }
        }
    })
}

pub fn fee(f: u64) -> Vec<u8> {
    entry(2, |e| {
        e.u64(f).unwrap();
    })
}

/// `[{entries}, {}, true, null]` followed by `tail`.
pub fn tx(entries: &[Vec<u8>], tail: &[u8]) -> Vec<u8> {
    let mut out = vec![0x84];
    out.extend(enc(|e| {
        e.map(entries.len() as u64).unwrap();
    }));
    for x in entries {
        out.extend(x);
    }
    out.extend([0xa0, 0xf5, 0xf6]);
    out.extend(tail);
    out
}

pub fn base() -> Vec<Vec<u8>> {
    vec![input(), outputs(&[&ENTERPRISE], &[]), fee(170_000)]
}

fn with(extra: Vec<u8>) -> Vec<u8> {
    let mut e = base();
    e.push(extra);
    tx(&e, &[])
}

fn with_assets(assets: Vec<u8>) -> Vec<u8> {
    tx(&[input(), outputs(&[&ENTERPRISE], &assets), fee(1)], &[])
}

/// Asset names with their quantities.
pub type Names<'a> = &'a [(&'a [u8], i64)];

/// `{policy: {name: quantity}}` maps, in the order given.
pub fn multiasset(policies: &[(&[u8], Names)]) -> Vec<u8> {
    enc(|e| {
        e.map(policies.len() as u64).unwrap();
        for (p, names) in policies {
            e.bytes(p).unwrap().map(names.len() as u64).unwrap();
            for (n, q) in names.iter() {
                e.bytes(n).unwrap().i64(*q).unwrap();
            }
        }
    })
}

/// CRC-32 (IEEE), as Byron addresses carry it.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                crc >> 1 ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A Byron address with a `derivation`-byte derivation path, the network
/// magic, and empty values under every attribute key in `empty_keys`.
pub fn byron(derivation: usize, empty_keys: &[u8]) -> Vec<u8> {
    let mut keys: Vec<u8> = vec![1, 2];
    keys.extend(empty_keys);
    keys.sort();
    let payload = enc(|e| {
        e.array(3).unwrap().bytes(&[3; 28]).unwrap();
        e.map(keys.len() as u64).unwrap();
        for k in &keys {
            e.u8(*k).unwrap();
            match k {
                1 => {
                    let inner = enc(|i| {
                        i.bytes(&vec![4; derivation]).unwrap();
                    });
                    e.bytes(&inner).unwrap();
                }
                2 => {
                    let inner = enc(|i| {
                        i.u32(764_824_073).unwrap();
                    });
                    e.bytes(&inner).unwrap();
                }
                _ => {
                    e.bytes(&[]).unwrap();
                }
            };
        }
        e.u8(0).unwrap();
    });
    enc(|e| {
        e.array(2)
            .unwrap()
            .tag(Tag::new(24))
            .unwrap()
            .bytes(&payload)
            .unwrap()
            .u32(crc32(&payload))
            .unwrap();
    })
}

/// Every hand-built case, named.
pub fn all() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |name: &str, tx: Vec<u8>| out.push((name.to_string(), tx));
    add("base", tx(&base(), &[]));
    add("one byte after the transaction", tx(&base(), &[0]));
    add("fee twice", with(fee(999)));
    add(
        "body key 99",
        with(entry(99, |e| {
            e.u8(1).unwrap();
        })),
    );
    add(
        "body key 6",
        with(entry(6, |e| {
            e.array(2).unwrap().map(0).unwrap().u8(1).unwrap();
        })),
    );
    add(
        "asset name twice",
        with_assets(multiasset(&[(&POLICY_A, &[(b"A", 1), (b"A", 2)])])),
    );
    add(
        "policy twice",
        with_assets(multiasset(&[
            (&POLICY_A, &[(b"A", 1)]),
            (&POLICY_A, &[(b"B", 2)]),
        ])),
    );
    add(
        "input twice",
        tx(
            &[
                entry(0, |e| {
                    e.array(2).unwrap();
                    for _ in 0..2 {
                        e.array(2).unwrap().bytes(&[7; 32]).unwrap().u8(0).unwrap();
                    }
                }),
                outputs(&[&ENTERPRISE], &[]),
                fee(1),
            ],
            &[],
        ),
    );
    add(
        "quantity 0",
        with_assets(multiasset(&[(&POLICY_A, &[(b"A", 0)])])),
    );
    add(
        "policy without names",
        with_assets(multiasset(&[(&POLICY_A, &[])])),
    );
    add("empty multi-asset", with_assets(multiasset(&[])));
    add(
        "assets out of order",
        with_assets(multiasset(&[
            (&POLICY_B, &[(b"Z", 1), (b"AA", 2)]),
            (&POLICY_A, &[(b"B", 3), (b"A", 4)]),
        ])),
    );
    add(
        "mint out of order",
        with(entry(9, |e| {
            e.writer_mut().extend(multiasset(&[
                (&POLICY_B, &[(b"Z", 1), (b"AA", -2)]),
                (&POLICY_A, &[(b"B", 3), (b"A", -4)]),
            ]));
        })),
    );
    add(
        "quote and backslash in a name",
        with_assets(multiasset(&[(&POLICY_A, &[(b"a\"b\\", 3)])])),
    );
    add(
        "stake registration",
        with(entry(4, |e| {
            e.array(1).unwrap().array(2).unwrap().u8(0).unwrap();
            e.array(2).unwrap().u8(0).unwrap().bytes(&[3; 28]).unwrap();
        })),
    );
    add(
        "genesis delegation certificate",
        with(entry(4, |e| {
            e.array(1).unwrap().array(4).unwrap().u8(5).unwrap();
            e.bytes(&[1; 28])
                .unwrap()
                .bytes(&[2; 28])
                .unwrap()
                .bytes(&[3; 32])
                .unwrap();
        })),
    );
    let mut five = tx(&base(), &[0]);
    five[0] = 0x85;
    add("transaction of 5 items", five);
    let mut indefinite = tx(&base(), &[0xff]);
    indefinite[0] = 0x9f;
    add("indefinite transaction array", indefinite);
    add(
        "fee in nine bytes",
        tx(
            &[
                input(),
                outputs(&[&ENTERPRISE], &[]),
                vec![0x02, 0x1b, 0, 0, 0, 0, 0, 0, 0, 5],
            ],
            &[],
        ),
    );
    add(
        "no inputs",
        tx(
            &[
                entry(0, |e| {
                    e.array(0).unwrap();
                }),
                outputs(&[&ENTERPRISE], &[]),
                fee(1),
            ],
            &[],
        ),
    );
    add(
        "network id 7",
        with(entry(15, |e| {
            e.u8(7).unwrap();
        })),
    );
    let mut net2 = ENTERPRISE;
    net2[0] = 0x62;
    add(
        "address on network 2",
        tx(&[input(), outputs(&[&net2], &[]), fee(1)], &[]),
    );
    let mut stake = ENTERPRISE;
    stake[0] = 0xe1;
    add(
        "reward address as output",
        tx(&[input(), outputs(&[&stake], &[]), fee(1)], &[]),
    );
    let mut w = tx(&base(), &[]);
    let l = w.len();
    w[l - 3] = 0xa1;
    w.splice(l - 2..l - 2, [0x18, 0x63, 0x01]);
    add("witness set key 99", w);
    let mut w = tx(&base(), &[]);
    let l = w.len();
    w[l - 3] = 0x01;
    add("witness set an integer", w);
    add(
        "validity end at the largest slot",
        with(entry(3, |e| {
            e.u64(u64::MAX).unwrap();
        })),
    );
    add(
        "validity end, no outputs",
        tx(
            &[
                input(),
                entry(1, |e| {
                    e.array(0).unwrap();
                }),
                fee(1),
                entry(3, |e| {
                    e.u64(204_055_974).unwrap();
                }),
            ],
            &[],
        ),
    );
    add(
        "validity end, mainnet",
        with(entry(3, |e| {
            e.u64(204_055_974).unwrap();
        })),
    );
    let byron_119 = byron(64, &[]);
    assert_eq!(byron_119.len(), 119);
    add(
        "Byron address of 119 bytes",
        tx(&[input(), outputs(&[&byron_119], &[]), fee(1)], &[]),
    );
    let mut keys: Vec<u8> = vec![0];
    keys.extend(3..=255);
    let byron_862 = byron(64, &keys);
    assert_eq!(byron_862.len(), 862);
    add(
        "Byron address of 862 bytes",
        tx(&[input(), outputs(&[&byron_862], &[]), fee(1)], &[]),
    );
    let mut bad_crc = byron(0, &[]);
    let l = bad_crc.len();
    bad_crc[l - 1] ^= 1;
    add(
        "Byron address, wrong checksum",
        tx(&[input(), outputs(&[&bad_crc], &[]), fee(1)], &[]),
    );
    let names: Vec<Vec<u8>> = (0..1489u32)
        .map(|i| (i as u16).to_be_bytes().to_vec())
        .collect();
    let limit: Vec<(&[u8], i64)> = names.iter().take(1488).map(|n| (n.as_slice(), 1)).collect();
    add(
        "1,488 names in one output",
        with_assets(multiasset(&[(&POLICY_A, &limit)])),
    );
    let over: Vec<(&[u8], i64)> = names.iter().map(|n| (n.as_slice(), 1)).collect();
    add(
        "1,489 names in one output",
        with_assets(multiasset(&[(&POLICY_A, &over)])),
    );
    out
}
