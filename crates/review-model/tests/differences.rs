//! What the model shows other than the Pi did before, for text the
//! Cardano decoder never writes (docs/dev/shared-review-model.md,
//! differences 3 to 5): what the interpreter wrote, not a re-reading of it.

mod common;
mod oracle;

use common::{shot, Shot};
use review_model::{state_bytes, Review};

fn first_screen(text: &str) -> Shot {
    let mut bits = vec![0; state_bytes(text.len())];
    let r = Review::new(text, 40, 11, &mut bits).unwrap_or_else(|e| panic!("{text}: {e}"));
    shot(&r)
}

fn rows(text: &str) -> Vec<String> {
    first_screen(text)
        .rows
        .into_iter()
        .map(|(t, _)| t)
        .collect()
}

#[test]
fn numbers_are_shown_as_written() {
    assert_eq!(
        rows(r#"{"a":1.50,"b":1e2,"c":-0,"d":123456789012345678901,"e":7,"f":-2.5E-3}"#),
        [
            "a: 1.50",
            "b: 1e2",
            "c: -0",
            "d: 123456789012345678901",
            "e: 7",
            "f: -2.5E-3"
        ]
    );
}

#[test]
fn a_repeated_key_shows_every_value_in_order() {
    assert_eq!(
        rows(r#"{"a":"1","b":"2","a":"3"}"#),
        ["a: 1", "b: 2", "a: 3"]
    );
}

#[test]
fn a_number_of_any_size_is_accepted_and_shown_as_written() {
    assert_eq!(
        rows(r#"{"big":1e400,"max":1.7976931348623158e308,"neg":-1e999}"#),
        ["big: 1e400", "max: 1.7976931348623158e308", "neg: -1e999"]
    );
}

#[test]
fn a_refusal_names_the_byte_and_the_rule() {
    let mut bits = vec![0; 16];
    let err = Review::new(r#"{"a":tru}"#, 22, 11, &mut bits)
        .err()
        .unwrap();
    match err {
        review_model::ReviewError::Malformed { at, reason } => {
            assert_eq!(at, 5, "{reason}");
            assert!(!reason.is_empty());
        }
        e => panic!("{e:?}"),
    }
}
