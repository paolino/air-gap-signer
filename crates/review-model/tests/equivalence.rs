//! The screens are unchanged: every review of the decoder corpora, and a
//! synthetic corpus of shapes other interpreters may write, driven
//! through every scenario of the walk at every grid, against the review
//! the Pi showed before (`tests/oracle`). Every step compares the outcome,
//! the count left to read and the whole screen.

mod common;
mod oracle;

use common::{compare_all, corpus_reviews, GRIDS};

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "levels of 4,029 rows: run in release (`just test-review-model`)"
)]
fn every_corpus_review_shows_the_screens_it_showed_before() {
    let (reviews, refused) = corpus_reviews();
    assert!(reviews.len() >= 240, "only {} reviews", reviews.len());
    let (steps, stopped) = compare_all(&reviews);
    println!(
        "{} reviews ({refused} inputs refused by the decoder), {} grids, {steps} steps compared, \
         {stopped} random walks stopped at a nested undo",
        reviews.len(),
        GRIDS.len()
    );
}

/// Shapes the Cardano decoder never writes; numbers are 64-bit integers
/// and keys are not repeated, so the oracle shows them as the model does.
fn synthetic(cols: usize) -> Vec<(String, String)> {
    let depth = |d: usize| format!("{}\"x\"{}", "[".repeat(d), "]".repeat(d));
    let objects = |d: usize| {
        let mut t = String::from("\"leaf\"");
        for i in 0..d {
            t = format!("{{\"level-{i}-with-a-long-key\":{t}}}");
        }
        t
    };
    let width = |n: usize| "w".repeat(n);
    let mut texts = vec![
        ("depth 127".into(), depth(127)),
        ("objects 60 deep".into(), objects(60)),
        ("top-level list".into(), r#"["a","b"]"#.into()),
        ("top-level nested list".into(), "[[1,2]]".into()),
        ("top-level list of objects".into(), r#"[{"a":"1"},{},[]]"#.into()),
        ("top-level string".into(), r#""hello""#.into()),
        ("top-level blank".into(), r#"" ""#.into()),
        ("top-level true".into(), "true".into()),
        ("top-level null".into(), "null".into()),
        ("top-level number".into(), "-17".into()),
        ("empty keys and values".into(), r#"{"":"v","k":"","e":{"":""}}"#.into()),
        (
            "empty lists and objects".into(),
            r#"{"e":{},"l":[],"n":{"e":{},"l":[],"ll":[[],{}]}}"#.into(),
        ),
        (
            "scalars".into(),
            r#"{"b":true,"f":false,"z":null,"max":18446744073709551615,"min":-9223372036854775808,"zero":0}"#
                .into(),
        ),
        (
            "non-ASCII".into(),
            r#"{"name":"東西","emoji":"😀","mix":"aéé","東":"key"}"#.into(),
        ),
        (
            "control characters and backslashes".into(),
            r#"{"t\tk":"a\tb","bs":"a\\b","nl":"line\nbreak","esc":"\\u{9}","q":"say \"hi\"","sl":"a\/b"}"#
                .into(),
        ),
        (
            "Unicode blanks at the ends".into(),
            r#"{"a":" x","b":"x　","c":" ","d":" lead","e":"trail\t","f":"\u000b","g":"in side"}"#
                .into(),
        ),
        (
            "escapes at the end of a string".into(),
            r#"{"a":"end\\","b":"q\"","c":"b\\　","d":"\\ ","e":"A","f":"\n","g":"x\\\\","h":"😀 ","i":"\\u0020"}"#
                .into(),
        ),
        (
            "whitespace around the text".into(),
            " \t\r\n{ \"a\" : [ \"1\" , \"2\" ] , \"b\" : { } }\n".into(),
        ),
        (
            "a value so long the page counter fills the header at 16 x 4".into(),
            format!(r#"{{"long":"{}"}}"#, "x".repeat(5_000)),
        ),
        (
            "a long key with a long value".into(),
            format!(r#"{{"{}":"{}"}}"#, "k".repeat(70), "v".repeat(70)),
        ),
        (
            "groups with cut names, one spanning pages".into(),
            format!(
                r#"{{"assets":{{"{}":{{"tok":"1"}},"{}":{{"a":"1","b":"2"}}}},"{}":{{"x":"1"}}}}"#,
                "p".repeat(56),
                "q".repeat(400),
                "h".repeat(30)
            ),
        ),
        (
            "many rows".into(),
            format!(
                "{{{}}}",
                (0..120)
                    .map(|i| format!(r#""k{i}":"{i}""#))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ),
    ];
    // `key: value` exactly cols - 2, cols - 1 and cols wide, at the top
    // (cols wide) and nested (cols - 2 wide); a key leaving exactly the
    // shortest value tail, and one column fewer.
    for n in [cols - 2, cols - 1, cols, cols + 1] {
        let value = width(n - 3);
        texts.push((
            format!("width {n}"),
            format!(
                r#"{{"k":"{value}","g":{{"k":"{value}"}},"l":["{}"]}}"#,
                width(n - 4)
            ),
        ));
    }
    for room in [8usize, 7] {
        let key = "k".repeat(cols - 2 - room);
        texts.push((
            format!("a key leaving {room} columns"),
            format!(
                r#"{{"{key}":"{}","g":{{"{key}":"{}"}}}}"#,
                width(40),
                width(40)
            ),
        ));
    }
    texts
}

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "slow in debug: run in release (`just test-review-model`)"
)]
fn every_synthetic_shape_shows_the_screens_it_showed_before() {
    let texts: Vec<_> = GRIDS
        .iter()
        .flat_map(|&(cols, _)| {
            synthetic(cols)
                .into_iter()
                .map(move |(name, text)| (format!("{name} (built for {cols} columns)"), text))
        })
        .collect();
    let (steps, _) = compare_all(&texts);
    println!("{steps} steps compared on the synthetic corpus");
}
