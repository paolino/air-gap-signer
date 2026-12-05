//! Transactions built by hand, one change each from a minimal one: the
//! rows of "What today's decoder accepts" in `docs/dev/streaming-decoder.md`
//! and the design reviewers' probes.

#![allow(dead_code)]

use pallas_codec::minicbor::data::Tag;
use pallas_codec::minicbor::Encoder;

const MAX_TX_BYTES: usize = cardano_tx::MAX_TX_BYTES;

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

fn credential(e: &mut E) {
    e.array(2).unwrap().u8(0).unwrap().bytes(&[3; 28]).unwrap();
}

fn anchor(e: &mut E) {
    e.array(2)
        .unwrap()
        .str("https://example.com/a")
        .unwrap()
        .bytes(&[4; 32])
        .unwrap();
}

fn interval(e: &mut E, num: u64, den: u64) {
    e.tag(Tag::new(30))
        .unwrap()
        .array(2)
        .unwrap()
        .u64(num)
        .unwrap()
        .u64(den)
        .unwrap();
}

fn reward_account(e: &mut E) {
    let mut a = [8u8; 29];
    a[0] = 0xe1;
    e.bytes(&a).unwrap();
}

fn action_id(e: &mut E) {
    e.array(2).unwrap().bytes(&[5; 32]).unwrap().u8(0).unwrap();
}

/// One certificate of each Conway kind, encoded.
fn certificate(kind: u8) -> Vec<u8> {
    enc(|e| {
        let drep = |e: &mut E| {
            e.array(2).unwrap().u8(0).unwrap().bytes(&[6; 28]).unwrap();
        };
        let items: u64 = match kind {
            0 | 1 | 14 | 15 | 18 | 7 | 8 | 9 | 17 => 3,
            2 => 3,
            3 => 10,
            4 => 3,
            10..=12 | 16 => 4,
            13 => 5,
            _ => 2,
        };
        let items = if matches!(kind, 0 | 1) { 2 } else { items };
        e.array(items).unwrap().u8(kind).unwrap();
        match kind {
            0 | 1 => credential(e),
            2 => {
                credential(e);
                e.bytes(&[7; 28]).unwrap();
            }
            3 => {
                e.bytes(&[7; 28]).unwrap().bytes(&[9; 32]).unwrap();
                e.u64(500).unwrap().u64(340).unwrap();
                interval(e, 1, 50);
                reward_account(e);
                e.tag(Tag::new(258))
                    .unwrap()
                    .array(1)
                    .unwrap()
                    .bytes(&[3; 28])
                    .unwrap();
                e.array(3).unwrap();
                e.array(4).unwrap().u8(0).unwrap().u16(3001).unwrap();
                e.bytes(&[127, 0, 0, 1]).unwrap().null().unwrap();
                e.array(3)
                    .unwrap()
                    .u8(1)
                    .unwrap()
                    .null()
                    .unwrap()
                    .str("relay.example")
                    .unwrap();
                e.array(2)
                    .unwrap()
                    .u8(2)
                    .unwrap()
                    .str("pool.example")
                    .unwrap();
                e.array(2)
                    .unwrap()
                    .str("https://example.com/p")
                    .unwrap()
                    .bytes(&[1; 32])
                    .unwrap();
            }
            4 => {
                e.bytes(&[7; 28]).unwrap().u64(600).unwrap();
            }
            7 | 8 | 17 => {
                credential(e);
                e.u64(2_000_000).unwrap();
            }
            9 => {
                credential(e);
                drep(e);
            }
            10 => {
                credential(e);
                e.bytes(&[7; 28]).unwrap();
                drep(e);
            }
            11 => {
                credential(e);
                e.bytes(&[7; 28]).unwrap().u64(2_000_000).unwrap();
            }
            12 => {
                credential(e);
                e.array(1).unwrap().u8(2).unwrap();
                e.u64(2_000_000).unwrap();
            }
            13 => {
                credential(e);
                e.bytes(&[7; 28]).unwrap();
                e.array(1).unwrap().u8(3).unwrap();
                e.u64(2_000_000).unwrap();
            }
            14 => {
                credential(e);
                credential(e);
            }
            15 | 18 => {
                credential(e);
                anchor(e);
            }
            _ => {
                credential(e);
                e.u64(500_000_000).unwrap().null().unwrap();
            }
        }
    })
}

/// One proposal of each governance action kind, encoded.
fn proposal(kind: u8) -> Vec<u8> {
    enc(|e| {
        e.array(4).unwrap().u64(100_000_000_000).unwrap();
        reward_account(e);
        match kind {
            0 => {
                e.array(4).unwrap().u8(0).unwrap();
                action_id(e);
                e.map(5).unwrap();
                e.u8(0).unwrap().u64(44).unwrap();
                e.u8(9).unwrap();
                interval(e, 3, 10);
                e.u8(18).unwrap().map(1).unwrap().u8(2).unwrap();
                e.array(3)
                    .unwrap()
                    .i64(-5)
                    .unwrap()
                    .u8(0)
                    .unwrap()
                    .u64(1 << 40)
                    .unwrap();
                e.u8(20)
                    .unwrap()
                    .array(2)
                    .unwrap()
                    .u64(14_000_000)
                    .unwrap()
                    .u64(10_000_000_000)
                    .unwrap();
                e.u8(25).unwrap().array(5).unwrap();
                for _ in 0..5 {
                    interval(e, 51, 100);
                }
                e.bytes(&[2; 28]).unwrap();
            }
            1 => {
                e.array(3).unwrap().u8(1).unwrap().null().unwrap();
                e.array(2).unwrap().u8(11).unwrap().u8(0).unwrap();
            }
            2 => {
                e.array(3).unwrap().u8(2).unwrap().map(1).unwrap();
                reward_account(e);
                e.u64(1_000_000).unwrap().null().unwrap();
            }
            3 => {
                e.array(2).unwrap().u8(3).unwrap();
                action_id(e);
            }
            4 => {
                e.array(5).unwrap().u8(4).unwrap().null().unwrap();
                e.tag(Tag::new(258)).unwrap().array(1).unwrap();
                credential(e);
                e.map(1).unwrap();
                e.array(2).unwrap().u8(1).unwrap().bytes(&[9; 28]).unwrap();
                e.u64(700).unwrap();
                interval(e, 2, 3);
            }
            5 => {
                e.array(3).unwrap().u8(5).unwrap().null().unwrap();
                e.array(2).unwrap();
                anchor(e);
                e.null().unwrap();
            }
            _ => {
                e.array(1).unwrap().u8(6).unwrap();
            }
        }
        anchor(e);
    })
}

/// A map-form output holding an inline datum of every Plutus data shape
/// and a reference script.
fn rich_output(script: Vec<u8>) -> Vec<u8> {
    let datum = enc(|e| {
        e.tag(Tag::new(121)).unwrap().array(6).unwrap();
        e.tag(Tag::new(1280)).unwrap().array(0).unwrap();
        e.tag(Tag::new(102))
            .unwrap()
            .array(2)
            .unwrap()
            .u64(1000)
            .unwrap();
        e.begin_array().unwrap().u8(1).unwrap().end().unwrap();
        e.tag(Tag::new(2)).unwrap().bytes(&[1; 20]).unwrap();
        e.tag(Tag::new(3)).unwrap().bytes(&[2; 9]).unwrap();
        e.begin_bytes()
            .unwrap()
            .bytes(&[3; 64])
            .unwrap()
            .bytes(&[4; 10])
            .unwrap()
            .end()
            .unwrap();
        e.map(1).unwrap().i64(-7).unwrap().bytes(b"x").unwrap();
    });
    enc(|e| {
        e.map(4).unwrap();
        e.u8(0).unwrap().bytes(&ENTERPRISE).unwrap();
        e.u8(1).unwrap().u64(3_000_000).unwrap();
        e.u8(2).unwrap().array(2).unwrap().u8(1).unwrap();
        e.tag(Tag::new(24)).unwrap().bytes(&datum).unwrap();
        e.u8(3)
            .unwrap()
            .tag(Tag::new(24))
            .unwrap()
            .bytes(&script)
            .unwrap();
    })
}

/// Every body field the review does not show, and the ones it does, in
/// one transaction.
fn every_field() -> Vec<u8> {
    let mut pointer = vec![0x41];
    pointer.extend([9; 28]);
    pointer.extend([0x81, 0x00, 0x02, 0x03]);
    let native = enc(|e| {
        e.array(2).unwrap().u8(0).unwrap();
        e.array(2).unwrap().u8(1).unwrap();
        e.array(3).unwrap();
        e.array(2).unwrap().u8(0).unwrap().bytes(&[1; 28]).unwrap();
        e.array(2).unwrap().u8(4).unwrap().u64(10).unwrap();
        e.begin_array().unwrap().u8(3).unwrap().i64(1).unwrap();
        e.begin_array().unwrap();
        e.array(2).unwrap().u8(5).unwrap().u64(99).unwrap();
        e.end().unwrap();
        e.end().unwrap();
    });
    let plutus_script = enc(|e| {
        e.array(2)
            .unwrap()
            .u8(3)
            .unwrap()
            .bytes(&[0x4d; 12])
            .unwrap();
    });
    let outputs = enc(|e| {
        e.u8(1).unwrap().array(4).unwrap();
        e.array(2)
            .unwrap()
            .bytes(&pointer)
            .unwrap()
            .u64(1_500_000)
            .unwrap();
        e.writer_mut().extend(rich_output(native.clone()));
        e.writer_mut().extend(rich_output(plutus_script.clone()));
        e.array(3)
            .unwrap()
            .bytes(&ENTERPRISE)
            .unwrap()
            .u64(1_000_000)
            .unwrap();
        e.bytes(&[6; 32]).unwrap();
    });
    let mut stake = [8u8; 29];
    stake[0] = 0xe1;
    let certificates = enc(|e| {
        e.u8(4)
            .unwrap()
            .tag(Tag::new(258))
            .unwrap()
            .array(17)
            .unwrap();
        for k in (0..=4).chain(7..=18) {
            e.writer_mut().extend(certificate(k));
        }
    });
    let proposals = enc(|e| {
        e.u8(20).unwrap().array(7).unwrap();
        for k in 0..=6 {
            e.writer_mut().extend(proposal(k));
        }
    });
    let mut entries = vec![
        input(),
        outputs,
        fee(200_000),
        entry(3, |e| {
            e.u64(204_055_974).unwrap();
        }),
        certificates,
        entry(5, |e| {
            e.map(1)
                .unwrap()
                .bytes(&stake)
                .unwrap()
                .u64(5_000_000)
                .unwrap();
        }),
        entry(7, |e| {
            e.bytes(&[1; 32]).unwrap();
        }),
        entry(8, |e| {
            e.u64(204_000_000).unwrap();
        }),
        entry(9, |e| {
            e.writer_mut()
                .extend(multiasset(&[(&POLICY_A, &[(b"tok", -3)])]));
        }),
        entry(11, |e| {
            e.bytes(&[2; 32]).unwrap();
        }),
        entry(13, |e| {
            e.array(1)
                .unwrap()
                .array(2)
                .unwrap()
                .bytes(&[7; 32])
                .unwrap()
                .u8(1)
                .unwrap();
        }),
        entry(14, |e| {
            e.tag(Tag::new(258))
                .unwrap()
                .array(1)
                .unwrap()
                .bytes(&[3; 28])
                .unwrap();
        }),
        entry(15, |e| {
            e.u8(1).unwrap();
        }),
        entry(16, |e| {
            e.array(2)
                .unwrap()
                .bytes(&ENTERPRISE)
                .unwrap()
                .u64(4_000_000)
                .unwrap();
        }),
        entry(17, |e| {
            e.u64(6_000_000).unwrap();
        }),
        entry(18, |e| {
            e.array(1)
                .unwrap()
                .array(2)
                .unwrap()
                .bytes(&[7; 32])
                .unwrap()
                .u8(2)
                .unwrap();
        }),
        entry(19, |e| {
            e.map(1)
                .unwrap()
                .array(2)
                .unwrap()
                .u8(2)
                .unwrap()
                .bytes(&[3; 28])
                .unwrap();
            e.map(1).unwrap();
            action_id(e);
            e.array(2).unwrap().u8(1).unwrap().null().unwrap();
        }),
        proposals,
        entry(21, |e| {
            e.u64(1_000_000_000_000).unwrap();
        }),
        entry(22, |e| {
            e.u64(1).unwrap();
        }),
    ];
    entries.sort();
    tx(&entries, &[])
}

/// Every hand-built case, named.
pub fn all() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    out.push(("every body field".into(), every_field()));
    for k in (0..=4).chain(7..=18) {
        out.push((
            format!("certificate kind {k}"),
            tx(
                &[
                    input(),
                    outputs(&[&ENTERPRISE], &[]),
                    fee(1),
                    enc(|e| {
                        e.u8(4).unwrap().array(1).unwrap();
                        e.writer_mut().extend(certificate(k));
                    }),
                ],
                &[],
            ),
        ));
    }
    for k in 0..=6 {
        out.push((
            format!("governance action {k}"),
            tx(
                &[
                    input(),
                    outputs(&[&ENTERPRISE], &[]),
                    fee(1),
                    enc(|e| {
                        e.u8(20).unwrap().array(1).unwrap();
                        e.writer_mut().extend(proposal(k));
                    }),
                ],
                &[],
            ),
        ));
    }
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

/// The largest review a valid transaction gives per byte: the mint at the
/// compact limit, 1,488 names of the printable ASCII `"` and `\` family
/// at quantity -24, then outputs each at the compact limit, filling
/// 16,384 bytes.
pub fn largest_review_tx() -> Vec<u8> {
    let names: Vec<Vec<u8>> = (0u32..)
        .map(|i| {
            let mut n = vec![b'"'];
            let mut i = i;
            while i > 0 {
                n.push(b' ' + (i % 95) as u8);
                i /= 95;
            }
            n
        })
        .take(1488)
        .collect();
    let minted: Vec<(&[u8], i64)> = names.iter().map(|n| (n.as_slice(), -24)).collect();
    let mint = multiasset(&[(&[5; 28], &minted)]);
    let held: Vec<(&[u8], i64)> = names.iter().map(|n| (n.as_slice(), 23)).collect();
    // `full` outputs of 1,488 names, then one of `partial` names.
    let build = |full: usize, partial: usize| {
        let sizes: Vec<usize> = (0..full)
            .map(|_| 1488)
            .chain((partial > 0).then_some(partial))
            .collect();
        let outputs = entry(1, |e| {
            e.array(sizes.len() as u64).unwrap();
            for &n in &sizes {
                e.array(2).unwrap().bytes(&ENTERPRISE).unwrap();
                e.array(2).unwrap().u64(2_000_000).unwrap();
                e.writer_mut().extend(multiasset(&[(&[6; 28], &held[..n])]));
            }
        });
        tx(
            &[
                input(),
                outputs,
                fee(1),
                entry(9, |e| {
                    e.writer_mut().extend(&mint);
                }),
            ],
            &[],
        )
    };
    let full = (0..)
        .take_while(|&f| build(f, 0).len() <= MAX_TX_BYTES)
        .last()
        .unwrap();
    let partial = (0..1488)
        .take_while(|&p| build(full, p).len() <= MAX_TX_BYTES)
        .last()
        .unwrap();
    build(full, partial)
}

/// A transaction filling `MAX_TX_BYTES` with asset names of `len` bytes
/// written with a `width`-byte length header (1, 2, 3, 5 or 9: shortest
/// form or not), sharing every byte but the last two, shuffled: the shape
/// family the fuel bound measures a comparison's cost on. One policy per
/// output, at most 1,488 names (256 when one byte long).
pub fn sort_shape_tx(width: usize, len: usize) -> Vec<u8> {
    let per_policy = if len == 1 { 256 } else { 1488 };
    let name = |i: usize| -> Vec<u8> {
        let mut n = vec![0x61u8; len];
        if len == 1 {
            n[0] = i as u8;
        } else {
            n[len - 2] = (i >> 8) as u8;
            n[len - 1] = i as u8;
        }
        let mut h = match width {
            1 => vec![0x40 | len as u8],
            2 => vec![0x58, len as u8],
            3 => vec![0x59, 0, len as u8],
            5 => vec![0x5a, 0, 0, 0, len as u8],
            _ => vec![0x5b, 0, 0, 0, 0, 0, 0, 0, len as u8],
        };
        h.extend(n);
        h
    };
    let mut seed = 0x2545_f491u32;
    let mut order: Vec<usize> = (0..per_policy).collect();
    for i in (1..order.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        order.swap(i, seed as usize % (i + 1));
    }
    let output = |count: usize| -> Vec<u8> {
        let mut o = enc(|e| {
            e.array(2).unwrap().bytes(&ENTERPRISE).unwrap();
            e.array(2).unwrap().u64(2_000_000).unwrap().map(1).unwrap();
            e.bytes(&[5; 28]).unwrap().map(count as u64).unwrap();
        });
        for &i in order.iter().filter(|&&i| i < count) {
            o.extend(name(i));
            o.push(0x01);
        }
        o
    };
    let build = |full: usize, last: usize| {
        let n = full + usize::from(last > 0);
        let mut outs = enc(|e| {
            e.u8(1).unwrap().array(n as u64).unwrap();
        });
        for _ in 0..full {
            outs.extend(output(per_policy));
        }
        if last > 0 {
            outs.extend(output(last));
        }
        tx(&[input(), outs, fee(1)], &[])
    };
    let full = (0..)
        .take_while(|&f| build(f, 0).len() <= MAX_TX_BYTES)
        .last()
        .unwrap();
    let last = (0..per_policy)
        .take_while(|&l| build(full, l).len() <= MAX_TX_BYTES)
        .last()
        .unwrap();
    build(full, last)
}
