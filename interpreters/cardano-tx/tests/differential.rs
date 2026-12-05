//! The streaming decoder against today's decoder (`oracle`), input by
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
    let hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let r = panic::catch_unwind(|| oracle::describe(cbor));
    panic::set_hook(hook);
    match r {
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
            _ => "not tag 24",
        })
    } else {
        Err(format!("{what:?} does not hold at byte {at}"))
    }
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

/// The largest slot whose time overflows, when the body has one.
fn overflowing_slot(b: &[u8]) -> Option<u64> {
    let root = tree::parse(b)?;
    let body = body(&root)?;
    [3, 8].into_iter().find_map(|k| match body.get(k)?.kind {
        Kind::Uint(s) if s.checked_add(1_591_566_291).is_none() => Some(s),
        _ => None,
    })
}

/// The outcome for one input: its class, or why it fails.
fn judge(b: &[u8]) -> Result<&'static str, String> {
    match (old(b), review(b)) {
        (Old::Shown(a), Ok(n)) if a == n => Ok("same review"),
        (Old::Shown(a), Ok(n)) => Err(format!("reviews differ:\n today: {a}\n   now: {n}")),
        (Old::Refused | Old::Panicked, Err(_)) => Ok("both refuse"),
        (Old::Shown(_), Err(reason)) => confirm(b, &reason).map_err(|e| format!("{reason}: {e}")),
        (Old::Refused, Ok(n)) => match without_witnesses(b).map(|c| old(&c)) {
            Some(Old::Shown(a)) if a == n => Ok("witness set or auxiliary data"),
            _ => Err(format!("today refuses, now reviewed: {n}")),
        },
        (Old::Panicked, Ok(n)) => match overflowing_slot(b) {
            Some(s) if n.contains(&format!("\"slot {s}\"")) => Ok("slot overflow (issue 70)"),
            _ => Err(format!("today panics, now: {n}")),
        },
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
    assert_eq!(inputs.len(), 49);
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

#[test]
fn the_committed_mainnet_sample() {
    let dir = repository().join("interpreters/cardano-tx/tests/mainnet");
    let inputs = directory(&dir);
    let tally = run(&inputs);
    // Every one was accepted by the ledger: none may be refused.
    assert_eq!(
        tally.get("same review").copied(),
        Some(inputs.len()),
        "{tally:?}"
    );
}

/// The uncommitted mainnet sample (`tools/mainnet_sample.py`), when
/// `MAINNET_SAMPLE` names its directory: run by hand, its tally recorded
/// in the design page.
#[test]
#[ignore]
fn the_whole_mainnet_sample() {
    let dir = PathBuf::from(std::env::var("MAINNET_SAMPLE").expect("MAINNET_SAMPLE")).join("tx");
    let inputs = directory(&dir);
    let tally = run(&inputs);
    assert_eq!(
        tally.get("same review").copied(),
        Some(inputs.len()),
        "{tally:?}"
    );
}
