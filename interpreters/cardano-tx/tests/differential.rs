//! Th    Some(cases::enc(|e| put(e, b, &root))) streamitems.iter().for_each(|i| put(e, b, i));ng decoder against today's decoder (`oracle`), input by
//! input. For each, one of:
//!
//! - both review, and the texts are equal byte for byte;
//! - both refuse;
//! - the decoder refuses for a listed reason that the test confirms on
//!   the input itself, with its own CBOR reader (`tree`);
//! - today's decoder refuses, the decoder reviews, and the difference is
//!   in the witness set or the auxiliary data: with those replaced by
//!   `{}` and null, today's decoder reviews it with the decoder's text;
//! - today's decoder panics on a validity slot whose time overflows 64
//!   bits (issue 70), and the decoder shows that slot as `slot N`.
//!
//! Anything else fails, the decoder reviewing what today's refuses
//! included. The design: `docs/dev/streaming-decoder.md`, Testing.

mod cases;
mod oracle;
mod tree;

use cardano_tx::{check, write, Workspace};
use std::collections::BTreeMap;
use std::fs;
use std::panic;
use std::path::{Path, PathBuf};
use tree::{Kind, Node};

fn review(cbor: &[u8]) -> Result<String, String> {
    let mut ws = Box::new(Workspace::new());
    let checked = check(cbor, &mut ws).map_err(|r| r.to_string())?;
    let mut text = String::new();
    write(cbor, &checked, &mut ws, &mut text, None).map_err(|_| "full".to_string())?;
    Ok(text)
}

enum Old {
    Shown(String),
    Refused,
    Panicked,
}

fn old(cbor: &[u8]) -> Old {
    // Today's decoder panics on a validity slot near 2^64 (issue 70):
    // its message is printed, the test goes on.
    match panic::catch_unwind(|| oracle::describe(cbor)) {
        Ok(Ok(v)) => Old::Shown(v.to_string()),
        Ok(Err(_)) => Old::Refused,
        Err(_) => Old::Panicked,
    }
}

fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every `.cbor` file of a directory, which must hold some.
fn directory(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir:?}: {e}"))
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "cbor"))
        .map(|e| (e.path().display().to_string(), fs::read(e.path()).unwrap()))
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no inputs in {dir:?}");
    out
}

const BODY_KEYS: [u64; 20] = [
    0, 1, 2, 3, 4, 5, 7, 8, 9, 11, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22,
];

/// The reason's text and position, from `not a Cardano transaction:
/// <what> at byte <at>`.
fn parse_reason(reason: &str) -> Option<(&str, usize)> {
    let rest = reason.strip_prefix("not a Cardano transaction: ")?;
    let (what, at) = rest.rsplit_once(" at byte ")?;
    Some((what, at.parse().ok()?))
}

fn body(root: &Node) -> Option<&Node> {
    root.items()?.first()
}

/// Confirm, independently of the decoder, that `reason` holds for `b`.
fn confirm(b: &[u8], reason: &str) -> Result<&'static str, String> {
    if reason == "the transaction is longer than 16384 bytes" {
        return (b.len() > 16_384)
            .then_some("longer than 16,384 bytes")
            .ok_or_else(|| "not longer".into());
    }
    let (what, at) = parse_reason(reason).ok_or("not a listed reason")?;
    let root = tree::parse(b).ok_or("the test's reader cannot read it")?;
    let path = root.path_to(at).unwrap_or_default();
    let node = path.last().copied();
    let parent = path.len().checked_sub(2).map(|i| path[i]);
    let is_key = |n: &Node, p: &Node| matches!(&p.kind, Kind::Map(ps) if ps.iter().any(|(k, _)| k.at == n.at));
    let ok = match what {
        "bytes follow the transaction" => root.end < b.len(),
        "a transaction is an array of four items" => root.items().is_none_or(|i| i.len() != 4),
        "a field the ledger does not know" => match (node, parent) {
            (Some(n), Some(p)) if is_key(n, p) => {
                let k = match n.kind {
                    Kind::Uint(k) => k,
                    _ => u64::MAX,
                };
                let witness = root.items().and_then(|i| i.get(1));
                if body(&root).is_some_and(|x| x.at == p.at) {
                    !BODY_KEYS.contains(&k)
                } else if witness.is_some_and(|w| w.at == p.at) {
                    k > 7
                } else {
                    false
                }
            }
            _ => false,
        },
        "a key appears twice" => match (node, parent) {
            (Some(n), Some(Node { kind: Kind::Map(pairs), .. })) => pairs
                .iter()
                .take_while(|(k, _)| k.at != n.at)
                .any(|(k, _)| k.same(n)),
            _ => false,
        },
        "an element appears twice" => match (node, parent) {
            (Some(n), Some(p)) => p
                .items()
                .is_some_and(|items| items.iter().take_while(|i| i.at != n.at).any(|i| i.same(n))),
            _ => false,
        },
        "the transaction has no inputs" => body(&root)
            .and_then(|x| x.get(0))
            .and_then(Node::items)
            .is_some_and(<[Node]>::is_empty),
        "a set or map the ledger requires to be non-empty is empty" => node.is_some_and(|n| {
            n.items().is_some_and(<[Node]>::is_empty)
                || matches!(&n.kind, Kind::Map(p) if p.is_empty())
        }),
        "an asset quantity is zero" => node.is_some_and(|n| matches!(n.kind, Kind::Uint(0))),
        "a policy holds no assets" => node.is_some_and(|n| matches!(&n.kind, Kind::Map(p) if p.is_empty())),
        "a multi-asset value is too big to compact" => node.is_some_and(|n| match &n.kind {
            Kind::Map(policies) => {
                let names: usize = policies
                    .iter()
                    .map(|(_, v)| match &v.kind {
                        Kind::Map(p) => p.len(),
                        _ => 0,
                    })
                    .sum();
                44 * names + 28 * policies.len() > 65_535
            }
            _ => false,
        }),
        "an address is on a network other than 0 or 1" => node.is_some_and(|n| {
            matches!(&n.kind, Kind::Bytes(a) if a.first().is_some_and(|h| h >> 4 <= 7 && h & 15 > 1))
        }),
        "an output address is not a payment address" => node.is_some_and(|n| {
            matches!(&n.kind, Kind::Bytes(a) if a.first().is_some_and(|h| h >> 4 >= 9))
        }),
        "a Byron address is longer than 128 bytes" => node.is_some_and(|n| {
            matches!(&n.kind, Kind::Bytes(a) if a.first().is_some_and(|h| h >> 4 == 8) && a.len() > 128)
        }),
        "a Byron address checksum does not match" => node.is_some_and(|n| match &n.kind {
            Kind::Bytes(a) => tree::parse(a).is_some_and(|addr| match addr.items() {
                Some([Node { kind: Kind::Tag(24, p), .. }, Node { kind: Kind::Uint(crc), .. }]) => {
                    matches!(&p.kind, Kind::Bytes(p) if u64::from(cases::crc32(p)) != *crc)
                }
                _ => false,
            }),
            _ => false,
        }),
        "a certificate kind the Conway ledger refuses" => {
            node.is_some_and(|n| matches!(n.kind, Kind::Uint(5 | 6)))
        }
        "a datum or script is not wrapped in tag 24" => {
            node.is_some_and(|n| matches!(n.kind, Kind::Tag(t, _) if t != 24))
        }
        "a byte string has the wrong length" => node.is_some_and(|n| match &n.kind {
            Kind::Bytes(a) => match a.first().map(|h| h >> 4) {
                Some(0..=3) => a.len() != 57,
                Some(6 | 7) => a.len() != 29,
                _ => false,
            },
            _ => false,
        }),
        "a Byron address is not in canonical form" => node.is_some_and(|n| {
            matches!(&n.kind, Kind::Bytes(a)
                if a.first().is_some_and(|h| h >> 4 == 8) && !byron_canonical(a))
        }),
        "a pointer address field is too wide or not in shortest form" => node.is_some_and(|n| {
            matches!(&n.kind, Kind::Bytes(a)
                if a.first().is_some_and(|h| matches!(h >> 4, 4 | 5)) && !pointer_ok(a))
        }),
        "embedded CBOR is not exactly one item" => root.containing(at).iter().any(|n| match &n.kind {
            Kind::Tag(24, inner) => match &inner.kind {
                Kind::Bytes(content) => tree::parse(content).is_none_or(|i| i.end != content.len()),
                _ => false,
            },
            _ => false,
        }),
        "an array has the wrong number of items" => {
            let body = body(&root);
            let outputs = body.and_then(|x| x.get(1)).and_then(Node::items).unwrap_or(&[]);
            let returned = body.and_then(|x| x.get(16));
            root.items().is_none_or(|i| i.len() != 4)
                || outputs.iter().chain(returned).any(|o| !output_ok(o))
        }
        _ => return Err(format!("no confirmation for {what:?}")),
    };
    if ok {
        Ok(match what {
            "bytes follow the transaction" => "bytes after the transaction",
            "a transaction is an array of four items" => "not four items",
            "a field the ledger does not know" => "unknown field",
            "a key appears twice" => "duplicate key",
            "an element appears twice" => "duplicate element",
            "the transaction has no inputs" => "no inputs",
            "a set or map the ledger requires to be non-empty is empty" => "empty",
            "an asset quantity is zero" => "zero quantity",
            "a policy holds no assets" => "empty policy",
            "a multi-asset value is too big to compact" => "too big to compact",
            "an address is on a network other than 0 or 1" => "address network",
            "an output address is not a payment address" => "not a payment address",
            "a Byron address is longer than 128 bytes" => "Byron address over 128 bytes",
            "a Byron address checksum does not match" => "Byron checksum",
            "a certificate kind the Conway ledger refuses" => "certificate kind 5 or 6",
            "a datum or script is not wrapped in tag 24" => "not tag 24",
            "a byte string has the wrong length" => "address length",
            "a pointer address field is too wide or not in shortest form" => "pointer address",
            "embedded CBOR is not exactly one item" => "embedded CBOR not one item",
            "a Byron address is not in canonical form" => "Byron address form",
            _ => "array length",
        })
    } else {
        Err(format!("{what:?} does not hold at byte {at}"))
    }
}

/// A pointer address's three variable-length integers: shortest form, at
/// most 32, 16 and 16 bits, nothing after (the ledger from protocol
/// version 9, `decodePtr`; shortest form because pallas shows them so).
fn pointer_ok(a: &[u8]) -> bool {
    let mut rest = a.get(29..).unwrap_or(&[]);
    for bits in [32, 16, 16] {
        if rest.first() == Some(&0x80) {
            return false;
        }
        let mut v: u128 = 0;
        loop {
            let Some((&x, tail)) = rest.split_first() else {
                return false;
            };
            rest = tail;
            v = v << 7 | u128::from(x & 0x7f);
            if v >> bits != 0 {
                return false;
            }
            if x & 0x80 == 0 {
                break;
            }
        }
    }
    rest.is_empty()
}

/// A Byron address whose bytes are its canonical encoding
/// `[24(bytes payload), crc]` (what pallas shows, re-encoded), with a
/// payload `[28-byte root, attributes map, type]`.
fn byron_canonical(a: &[u8]) -> bool {
    let Some(addr) = tree::parse(a).filter(|n| n.end == a.len()) else {
        return false;
    };
    let (payload, crc) = match addr.items() {
        Some(
            [Node {
                kind: Kind::Tag(24, p),
                ..
            }, Node {
                kind: Kind::Uint(c),
                ..
            }],
        ) => match &p.kind {
            Kind::Bytes(p) => (p.clone(), *c),
            _ => return false,
        },
        _ => return false,
    };
    let canonical = cases::enc(|e| {
        e.array(2).unwrap();
        e.tag(pallas_codec::minicbor::data::Tag::new(24)).unwrap();
        e.bytes(&payload).unwrap().u64(crc).unwrap();
    });
    let shape = tree::parse(&payload).is_some_and(|p| {
        p.end == payload.len()
            && matches!(p.items(), Some([
                Node { kind: Kind::Bytes(root), .. },
                Node { kind: Kind::Map(_), .. },
                Node { kind: Kind::Uint(_), .. },
            ]) if root.len() == 28)
    });
    canonical == a && shape
}

/// An output as the Conway grammar has it: `{0: address, 1: value, ...}`,
/// or `[address, value]` with an optional datum hash, the value a coin or
/// `[coin, multi-asset]`.
fn output_ok(o: &Node) -> bool {
    let value_ok = |v: &Node| match &v.kind {
        Kind::Uint(_) => true,
        Kind::Array(pair) => {
            pair.len() == 2
                && matches!(pair[0].kind, Kind::Uint(_))
                && matches!(pair[1].kind, Kind::Map(_))
        }
        _ => false,
    };
    match &o.kind {
        Kind::Map(_) => o.get(1).is_some_and(value_ok),
        Kind::Array(items) => {
            (2..=3).contains(&items.len())
                && matches!(items[0].kind, Kind::Bytes(_))
                && value_ok(&items[1])
                && items
                    .get(2)
                    .is_none_or(|h| matches!(h.kind, Kind::Bytes(_)))
        }
        _ => false,
    }
}

/// `b` re-encoded with every array and map of definite length, inside
/// tag-24 embedded CBOR too, strings copied as written: pallas refuses some
/// indefinite-length arrays the ledger reads (`decodeRecordSum` reads
/// either length).
fn definite(b: &[u8]) -> Option<Vec<u8>> {
    use pallas_codec::minicbor::data::Tag;
    use pallas_codec::minicbor::Encoder;
    fn put(e: &mut Encoder<&mut Vec<u8>>, b: &[u8], n: &Node) {
        match &n.kind {
            Kind::Bytes(_) | Kind::Text(_) | Kind::Simple(_) | Kind::Float => {
                e.writer_mut().extend_from_slice(&b[n.at..n.end]);
            }
            Kind::Uint(v) => {
                e.u64(*v).unwrap();
            }
            Kind::Nint(v) => {
                e.int((-1 - i128::from(*v)).try_into().unwrap()).unwrap();
            }
            Kind::Array(items) => {
                e.array(items.len() as u64).unwrap();
                items.iter().for_each(|i| put(e, b, i));
            }
            Kind::Map(pairs) => {
                e.map(pairs.len() as u64).unwrap();
                for (k, v) in pairs {
                    put(e, b, k);
                    put(e, b, v);
                }
            }
            Kind::Tag(24, inner) => {
                e.tag(Tag::new(24)).unwrap();
                match &inner.kind {
                    Kind::Bytes(content) => {
                        let rewritten = definite(content).unwrap_or_else(|| content.clone());
                        e.bytes(&rewritten).unwrap();
                    }
                    _ => put(e, b, inner),
                }
            }
            Kind::Tag(t, inner) => {
                e.tag(Tag::new(*t)).unwrap();
                put(e, b, inner);
            }
        }
    }
    let root = tree::parse(b).filter(|r| r.end == b.len())?;
    Some(cases::enc(|e| put(e, b, &root)))
}

/// `b` with its witness set replaced by `{}` and its auxiliary data by null.
fn without_witnesses(b: &[u8]) -> Option<Vec<u8>> {
    let root = tree::parse(b)?;
    let items = root.items()?;
    let (w, aux) = (items.get(1)?, items.get(3)?);
    let mut out = b[..w.at].to_vec();
    out.push(0xa0);
    out.extend(&b[w.end..aux.at]);
    out.push(0xf6);
    out.extend(&b[aux.end..]);
    Some(out)
}

/// The validity fields whose slot's time overflows 64-bit Unix seconds
/// (issue 70), with their slots.
fn overflowing_slots(b: &[u8]) -> Vec<(&'static str, u64)> {
    let Some(root) = tree::parse(b) else {
        return vec![];
    };
    let Some(body) = body(&root) else {
        return vec![];
    };
    [(8, "valid_from"), (3, "valid_until")]
        .into_iter()
        .filter_map(|(k, name)| match body.get(k)?.kind {
            Kind::Uint(s) if s.checked_add(1_591_566_291).is_none() => Some((name, s)),
            _ => None,
        })
        .collect()
}

/// Today's review with issue 70 corrected: each overflowing slot shown as
/// `slot N`, where today's release build shows a wrapped date.
fn corrected(today: &str, slots: &[(&str, u64)]) -> String {
    let mut text = today.to_string();
    for (name, slot) in slots {
        let key = format!("\"{name}\":\"");
        if let Some(start) = text.find(&key).map(|i| i + key.len()) {
            let end = start + text[start..].find('"').unwrap_or(0);
            text.replace_range(start..end, &format!("slot {slot}"));
        }
    }
    text
}

/// The outcome for one input: its class, or why it fails.
fn judge(b: &[u8]) -> Result<&'static str, String> {
    match (old(b), review(b)) {
        (Old::Shown(a), Ok(n)) if a == n => Ok("same review"),
        (Old::Shown(a), Ok(n)) => {
            let slots = overflowing_slots(b);
            if !slots.is_empty() && corrected(&a, &slots) == n {
                Ok("slot overflow (issue 70)")
            } else {
                Err(format!("reviews differ:\n today: {a}\n   now: {n}"))
            }
        }
        (Old::Refused | Old::Panicked, Err(_)) => Ok("both refuse"),
        (Old::Shown(_), Err(reason)) => confirm(b, &reason).map_err(|e| format!("{reason}: {e}")),
        (Old::Refused, Ok(n)) => match without_witnesses(b).map(|c| old(&c)) {
            Some(Old::Shown(a)) if a == n => Ok("witness set or auxiliary data"),
            _ => {
                // Written with definite lengths, both read it alike.
                let rewritten = definite(b).filter(|d| d != b);
                match rewritten.as_deref().map(|d| (old(d), review(d))) {
                    Some((Old::Shown(a), Ok(m))) if a == m => {
                        Ok("indefinite length pallas does not read")
                    }
                    Some((Old::Shown(a), Ok(m))) => Err(format!(
                        "today refuses, now reviewed: {n}\n definite lengths, today: {a}\n definite lengths, now: {m}"
                    )),
                    Some((_, m)) => Err(format!(
                        "today refuses, now reviewed: {n}\n definite lengths: today refuses, now {m:?}; {:?}",
                        rewritten.as_deref().map(|d| oracle::describe(d).err())
                    )),
                    None => Err(format!("today refuses, now reviewed: {n}")),
                }
            }
        },
        (Old::Panicked, Ok(n)) => {
            let slots = overflowing_slots(b);
            let shown = slots
                .iter()
                .all(|(name, s)| n.contains(&format!("\"{name}\":\"slot {s}\"")));
            if !slots.is_empty() && shown {
                Ok("slot overflow (issue 70)")
            } else {
                Err(format!("today panics, now: {n}"))
            }
        }
    }
}

/// Judge every input; fail listing every input that does not pass.
fn run(inputs: &[(String, Vec<u8>)]) -> BTreeMap<&'static str, usize> {
    assert!(!inputs.is_empty(), "no inputs");
    let mut tally = BTreeMap::new();
    let mut failures = Vec::new();
    for (name, b) in inputs {
        match judge(b) {
            Ok(class) => *tally.entry(class).or_insert(0) += 1,
            Err(e) => failures.push(format!("{name}: {e}")),
        }
    }
    println!("{} inputs: {tally:?}", inputs.len());
    assert!(
        failures.is_empty(),
        "{} of {} inputs fail:\n{}",
        failures.len(),
        inputs.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    tally
}

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut all = directory(&repository().join("interpreters/cardano-tx/tests/fixtures"));
    all.push((
        "preprod-49e751bf".into(),
        fs::read(repository().join("crates/signer-pi/tests/fixtures/preprod-49e751bf.cbor"))
            .unwrap(),
    ));
    assert_eq!(all.len(), 5);
    all
}

#[test]
fn the_fixtures_and_board_corpora_are_reviewed_as_today() {
    let mut inputs = fixtures();
    inputs.extend(directory(
        &repository().join("firmware/stm32-decoder/inputs"),
    ));
    inputs.extend(directory(
        &repository().join("hardware/stm32-measurements/decoder-footprint/inputs"),
    ));
    assert_eq!(inputs.len(), 55);
    let tally = run(&inputs);
    // The four mainnet fixtures and the preprod one are reviewed alike.
    assert!(
        tally.get("same review").copied().unwrap_or(0) >= 5,
        "{tally:?}"
    );
}

#[test]
fn the_hand_built_cases_are_reviewed_as_today_or_refused_for_their_reason() {
    run(&cases::all());
}

#[test]
fn every_prefix_of_every_fixture() {
    let mut inputs = Vec::new();
    for (name, b) in fixtures() {
        for n in 0..b.len() {
            inputs.push((format!("{name}[..{n}]"), b[..n].to_vec()));
        }
    }
    run(&inputs);
}

#[test]
fn every_byte_of_every_fixture_replaced() {
    const VALUES: [u8; 8] = [0x00, 0x18, 0x41, 0x60, 0x80, 0xa0, 0xd8, 0xff];
    let mut inputs = Vec::new();
    for (name, b) in fixtures() {
        for i in 0..b.len() {
            for v in VALUES {
                if b[i] != v {
                    let mut m = b.clone();
                    m[i] = v;
                    inputs.push((format!("{name}[{i}]={v:02x}"), m));
                }
            }
        }
    }
    run(&inputs);
}

/// Every mainnet transaction was accepted by the ledger: each must be
/// reviewed, as today or with issue 70 corrected, and none refused.
fn assert_all_reviewed(tally: &BTreeMap<&str, usize>, total: usize) {
    let reviewed = tally.get("same review").copied().unwrap_or(0)
        + tally.get("slot overflow (issue 70)").copied().unwrap_or(0);
    assert_eq!(reviewed, total, "{tally:?}");
}

#[test]
fn the_committed_mainnet_sample() {
    let dir = repository().join("interpreters/cardano-tx/tests/mainnet");
    let inputs = directory(&dir);
    assert_all_reviewed(&run(&inputs), inputs.len());
}

/// The uncommitted mainnet sample (`tools/mainnet_sample.py`), when
/// `MAINNET_SAMPLE` names its directory: run by hand, its tally recorded
/// in the design page.
#[test]
#[ignore]
fn the_whole_mainnet_sample() {
    let dir = PathBuf::from(std::env::var("MAINNET_SAMPLE").expect("MAINNET_SAMPLE")).join("tx");
    let inputs = directory(&dir);
    assert_all_reviewed(&run(&inputs), inputs.len());
}
