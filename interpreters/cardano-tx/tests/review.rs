//! What the review says in the cases the design names, and the bounds on
//! its size.

mod cases;

use cardano_tx::{check, write, Full, Refusal, Sink, Workspace, MAX_TX_BYTES, REVIEW_MAX};
use cases::{base, entry, fee, input, multiasset, tx, ENTERPRISE};

fn review(cbor: &[u8]) -> Result<String, String> {
    let mut ws = Box::new(Workspace::new());
    let checked = check(cbor, &mut ws).map_err(|r| r.to_string())?;
    let mut text = String::new();
    write(cbor, &checked, &mut ws, &mut text, None).map_err(|_| "full".to_string())?;
    Ok(text)
}

fn case(name: &str) -> Vec<u8> {
    cases::all().into_iter().find(|c| c.0 == name).unwrap().1
}

#[test]
fn assets_and_mint_are_listed_in_byte_order() {
    let text = review(&case("assets out of order")).unwrap();
    let p5 = "05".repeat(28);
    let p6 = "06".repeat(28);
    assert!(
        text.contains(&format!(
            "\"assets\":{{\"{p5}\":{{\"A (41)\":\"4\",\"B (42)\":\"3\"}},\"{p6}\":{{\"AA (4141)\":\"2\",\"Z (5a)\":\"1\"}}}}"
        )),
        "{text}"
    );
    let text = review(&case("mint out of order")).unwrap();
    assert!(
        text.contains(&format!(
            "\"mint\":{{\"{p5}\":{{\"A (41)\":\"-4\",\"B (42)\":\"3\"}},\"{p6}\":{{\"AA (4141)\":\"-2\",\"Z (5a)\":\"1\"}}}}"
        )),
        "{text}"
    );
}

/// Issue 70: the time of the largest slot does not fit 64-bit Unix
/// seconds; today's decoder panics in a debug build and shows a date in
/// 2020 in a release build.
#[test]
fn the_largest_validity_slot_is_shown_as_a_slot() {
    let text = review(&case("validity end at the largest slot")).unwrap();
    assert!(
        text.contains("\"valid_until\":\"slot 18446744073709551615\""),
        "{text}"
    );
}

#[test]
fn a_mainnet_slot_is_shown_as_a_date_only_with_a_shelley_output() {
    let text = review(&case("validity end, mainnet")).unwrap();
    assert!(
        text.contains("\"valid_until\":\"2026-11-25 15:57:45 UTC (slot 204055974)\""),
        "{text}"
    );
    let text = review(&case("validity end, no outputs")).unwrap();
    assert!(
        text.contains("\"valid_until\":\"slot 204055974\""),
        "{text}"
    );
}

#[test]
fn a_transaction_over_the_size_limit_is_refused_for_its_size() {
    let mut long = tx(&base(), &[]);
    long.resize(MAX_TX_BYTES + 1, 0);
    let mut ws = Box::new(Workspace::new());
    assert_eq!(check(&long, &mut ws), Err(Refusal::TooLong));
    assert_eq!(
        Refusal::TooLong.to_string(),
        "the transaction is longer than 16384 bytes"
    );
}

#[test]
fn byron_addresses_up_to_128_bytes_are_shown_and_longer_ones_refused() {
    let shown = review(&case("Byron address of 119 bytes")).unwrap();
    // 119 bytes are 163 base58 characters.
    let address = shown
        .split("\"address\":\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    assert_eq!(address.len(), 163, "{shown}");
    let refused = review(&case("Byron address of 862 bytes")).unwrap_err();
    assert!(
        refused.contains("a Byron address is longer than 128 bytes"),
        "{refused}"
    );
}

struct Small(usize);

impl Sink for Small {
    fn write(&mut self, text: &str) -> Result<(), Full> {
        self.0 = self.0.checked_sub(text.len()).ok_or(Full)?;
        Ok(())
    }
}

#[test]
fn a_sink_without_room_reports_full() {
    let cbor = tx(&base(), &[]);
    let mut ws = Box::new(Workspace::new());
    let checked = check(&cbor, &mut ws).unwrap();
    assert_eq!(
        write(&cbor, &checked, &mut ws, &mut Small(10), None),
        Err(Full)
    );
    assert_eq!(
        write(&cbor, &checked, &mut ws, &mut Small(10_000), None),
        Ok(())
    );
}

#[test]
fn the_largest_review_fits_the_output_buffer() {
    let cbor = cases::largest_review_tx();
    assert!(cbor.len() > MAX_TX_BYTES - 8, "{}", cbor.len());
    let text = review(&cbor).unwrap();
    println!(
        "{} bytes give a {}-byte review, {:.3} per byte",
        cbor.len(),
        text.len(),
        text.len() as f64 / cbor.len() as f64
    );
    assert!(text.len() <= REVIEW_MAX, "{}", text.len());
    // Control: the same review does not fit a buffer a tenth the size.
    let mut ws = Box::new(Workspace::new());
    let checked = check(&cbor, &mut ws).unwrap();
    assert_eq!(
        write(&cbor, &checked, &mut ws, &mut Small(REVIEW_MAX / 10), None),
        Err(Full)
    );
}

/// Every body field, the 17 certificate kinds and the 7 governance actions
/// are read and reviewed (the differential test holds the text to today's).
#[test]
fn every_field_and_kind_is_reviewed() {
    for (name, cbor) in cases::all() {
        let wanted = name == "every body field"
            || name.starts_with("certificate kind")
            || name.starts_with("governance action");
        if wanted {
            review(&cbor).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }
    let text = review(&case("every body field")).unwrap();
    assert!(text.contains("\"certificates\":[\"Conway\""), "{text}");
    assert_eq!(text.matches("\"Conway\"").count(), 17, "{text}");
}

/// The board's copy of the costliest valid transaction found is the one
/// the cases build, byte for byte.
#[test]
fn the_boards_largest_review_input_is_the_generated_one() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../firmware/stm32-decoder/inputs/largest-review-16383.cbor"
    );
    assert_eq!(std::fs::read(path).unwrap(), cases::largest_review_tx());
}
