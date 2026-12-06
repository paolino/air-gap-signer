//! The model refuses a text exactly when `serde_json` did on the Pi, but
//! for a number outside a 64-bit float's range, which it accepts
//! (docs/dev/shared-review-model.md, "Refusals").

mod common;
mod oracle;

use review_model::{state_bytes, Review, ReviewError};

/// Whether the model refuses `text` as malformed.
fn model_refuses(text: &str) -> bool {
    let mut bits = vec![0; state_bytes(text.len())];
    match Review::new(text, 22, 11, &mut bits) {
        Err(ReviewError::Malformed { .. }) => true,
        Ok(_) | Err(ReviewError::Empty) => false,
        Err(e) => panic!("{text:?}: {e:?}"),
    }
}

/// Whether the model must refuse `text`: `serde_json` refuses it, for a
/// reason other than a number's range.
fn should_refuse(text: &str) -> bool {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(_) => false,
        // `serde_json` stops at the number: ask again with a number in
        // range in its place, to learn whether the rest is well formed.
        Err(e) if e.to_string().starts_with("number out of range") => {
            let line_start: usize = text
                .split_inclusive('\n')
                .take(e.line() - 1)
                .map(str::len)
                .sum();
            let at = line_start + e.column() - 1;
            let number =
                |b: u8| b.is_ascii_digit() || matches!(b, b'e' | b'E' | b'+' | b'-' | b'.');
            let bytes = text.as_bytes();
            let mut start = at.min(bytes.len() - 1);
            while start > 0 && number(bytes[start - 1]) {
                start -= 1;
            }
            let mut end = start;
            while end < bytes.len() && number(bytes[end]) {
                end += 1;
            }
            should_refuse(&format!("{}0{}", &text[..start], &text[end..]))
        }
        Err(_) => true,
    }
}

fn check(text: &str) {
    let shown: String = text.chars().take(120).collect();
    assert_eq!(
        model_refuses(text),
        should_refuse(text),
        "{shown:?} ({} bytes): serde_json says {:?}",
        text.len(),
        serde_json::from_str::<serde_json::Value>(text)
            .err()
            .map(|e| e.to_string())
    );
}

#[test]
fn each_rule_refuses_as_serde_json_did() {
    let deep = |d: usize| format!("{}{}", "[".repeat(d), "]".repeat(d));
    let deep_objects = |d: usize| format!("{}1{}", "{\"k\":".repeat(d), "}".repeat(d));
    let cases: Vec<String> = [
        // values
        "",
        " ",
        "{",
        "}",
        "[",
        "]",
        "{]",
        "[}",
        "nul",
        "nulll",
        "True",
        "tru",
        "fals",
        "x",
        "{\"a\":1,}",
        "[1,]",
        "[,1]",
        "{,}",
        "{\"a\"}",
        "{\"a\":}",
        "{\"a\" 1}",
        "{1:2}",
        "{\"a\":1 \"b\":2}",
        "[1 2]",
        "\"a\" \"b\"",
        "{} {}",
        "[]]",
        "{}x",
        "1 2",
        // strings
        "\"abc",
        "\"a\\\"",
        "\"\\x\"",
        "\"\\u12\"",
        "\"\\u12g4\"",
        "\"\\U0041\"",
        "\"\t\"",
        "\"\n\"",
        "\"\u{1}\"",
        "\"\u{1f}\"",
        "\"\u{7f}\"",
        "\"\\/\"",
        "\"\\b\\f\\n\\r\\t\"",
        "'a'",
        // surrogates
        "\"\\uD800\"",
        "\"\\uDBFF\"",
        "\"\\uDC00\"",
        "\"\\uDFFF\"",
        "\"\\uD800\\u0041\"",
        "\"\\uD800\\uD800\"",
        "\"\\uDC00\\uD800\"",
        "\"\\uD800x\"",
        "\"\\uD83D\\uDE00\"",
        "\"\\ud83d\\ude00\"",
        // numbers
        "01",
        "-01",
        "00",
        "-",
        "+1",
        "1.",
        ".1",
        "1.e1",
        "1e",
        "1e+",
        "1E-",
        "-a",
        "0x10",
        "1e1.5",
        "--1",
        "-0",
        "0.0e-0",
        "1E+2",
        "NaN",
        "Infinity",
        "-Infinity",
        "1_000",
        "123456789012345678901234567890",
        "1e400",
        "-1e400",
        "1.7976931348623158e308",
        "1.79769313486231579e308",
        "4.9e-324",
        "1e-400",
        // whitespace and the byte-order mark
        "\u{feff}{}",
        "{}\u{feff}",
        " {} ",
        "\t\r\n[]\t\r\n",
        "\u{a0}[]",
        "[\u{a0}]",
        "\u{b}[]",
        "\u{c}[]",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([
        deep(127),
        deep(128),
        deep(200),
        deep_objects(127),
        deep_objects(128),
    ])
    .collect();
    for text in &cases {
        check(text);
    }
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "slow in debug: run in release (`just test-review-model`)"
)]
fn every_truncation_and_mutation_of_the_corpus_reviews_refuses_as_serde_json_did() {
    let (reviews, _) = common::corpus_reviews();
    let interesting = b"\"\\{}[],:0-e.+ uxtfn\x01";
    let mut checked = 0u64;
    for (_, text) in &reviews {
        if text.len() <= 2048 {
            for i in (0..text.len()).filter(|&i| text.is_char_boundary(i)) {
                check(&text[..i]);
                checked += 1;
            }
        }
        let mut seed = common::seed(text);
        let mut bytes = text.as_bytes().to_vec();
        for _ in 0..1_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let at = (seed % bytes.len() as u64) as usize;
            if !bytes[at].is_ascii() {
                continue;
            }
            let was = bytes[at];
            bytes[at] = interesting[(seed >> 32) as usize % interesting.len()];
            check(std::str::from_utf8(&bytes).unwrap());
            bytes[at] = was;
            checked += 1;
        }
    }
    println!("{checked} texts checked against serde_json");
}
