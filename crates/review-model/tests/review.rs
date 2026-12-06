//! How the review behaves, press by press: the tests `signer-core`'s
//! `review.rs` held, now from the review's JSON text.

mod common;
mod oracle;

use review_model::{state_bytes, ButtonEvent, Outcome, Review, ReviewError, ScreenKind};

const ADDR: &str = "addr_test1qz2fxv2umyhttkxyxp8x0dlpdt3k6cwng5pxj3jhsydzer3jcu5d8ps7zex2k2xt3uqxgjqnnj83ws8lhrn648jjxtwq2ytjqp";

fn tx() -> String {
    format!(
        r#"{{"fee":"171485","outputs":[{{"address":"{ADDR}","lovelace":"5000000"}},{{"address":"addr1vrgp","lovelace":"94828515"}}]}}"#
    )
}

fn at(text: &str, cols: usize, rows: usize) -> Result<Review<'static, 'static>, ReviewError> {
    let text: &'static str = Box::leak(text.to_string().into_boxed_str());
    let bits = Box::leak(vec![0u8; state_bytes(text.len())].into_boxed_slice());
    Review::new(text, cols, rows, bits)
}

fn review(text: &str) -> Review<'static, 'static> {
    at(text, 22, 11).expect("grid is large enough")
}

/// Thirty values all keyed `k`.
fn thirty() -> String {
    let fields: Vec<String> = (0..30).map(|i| format!(r#""k":"{i}""#)).collect();
    format!("{{{}}}", fields.join(","))
}

fn level(r: &Review) -> (String, Vec<String>, usize) {
    let s = common::shot(r);
    assert_eq!(s.kind, ScreenKind::Overview, "expected a level, got {s:#?}");
    let selected = s.rows.iter().position(|(_, m)| m.selected).unwrap();
    (
        s.header,
        s.rows.into_iter().map(|(t, _)| t).collect(),
        selected,
    )
}

fn detail(r: &Review) -> (String, Vec<String>) {
    let s = common::shot(r);
    assert_eq!(s.kind, ScreenKind::Detail, "expected detail, got {s:#?}");
    (s.header, s.rows.into_iter().map(|(t, _)| t).collect())
}

/// `(text, pending, waived)` of the rows on screen.
fn marks(r: &Review) -> Vec<(String, bool, bool)> {
    let s = common::shot(r);
    assert_eq!(s.kind, ScreenKind::Overview);
    s.rows
        .into_iter()
        .map(|(t, m)| (t, m.pending, m.waived))
        .collect()
}

/// Move the cursor to the row whose text starts with `prefix`.
fn select(r: &mut Review, prefix: &str) {
    for _ in 0..50 {
        let (_, rows, sel) = level(r);
        if rows[sel].starts_with(prefix) {
            return;
        }
        r.handle(ButtonEvent::Down);
    }
    panic!("no row starting with {prefix:?}");
}

#[test]
fn each_group_lists_its_entries_under_it() {
    let r = review(&tx());
    let (header, rows, sel) = level(&r);
    assert!(header.starts_with("REVIEW "), "{header}");
    assert_eq!(rows, vec!["fee: 171485", "outputs", "  _0", "  _1"]);
    assert_eq!(sel, 0);
}

#[test]
fn rows_still_needing_attention_are_marked_pending_until_done() {
    let pending = |r: &Review| {
        marks(r)
            .into_iter()
            .map(|(t, p, _)| (t, p))
            .collect::<Vec<_>>()
    };
    let mut r = review(&tx());
    assert_eq!(
        pending(&r),
        vec![
            ("fee: 171485".to_string(), false),
            ("outputs".to_string(), true),
            ("  _0".to_string(), true),
            ("  _1".to_string(), true),
        ]
    );
    select(&mut r, "  _1");
    r.handle(ButtonEvent::Open);
    r.handle(ButtonEvent::Back);
    let after = pending(&r);
    assert_eq!(
        after[3],
        ("  _1".to_string(), false),
        "[1] done once its fields were shown"
    );
    assert_eq!(
        after[2],
        ("  _0".to_string(), true),
        "[0] still hides a cut address"
    );
    assert!(
        after[1].1,
        "the heading stays pending while anything under it is"
    );
}

#[test]
fn the_cursor_never_stops_on_a_heading() {
    let mut r = review(&tx());
    let mut visited = Vec::new();
    for _ in 0..4 {
        let (_, rows, sel) = level(&r);
        visited.push(rows[sel].clone());
        r.handle(ButtonEvent::Down);
    }
    assert_eq!(visited, vec!["fee: 171485", "  _0", "  _1", "fee: 171485"]);
    let mut r = review(&tx());
    r.handle(ButtonEvent::Up);
    let (_, rows, sel) = level(&r);
    assert_eq!(
        rows[sel], "  _1",
        "up from the first field wraps past the heading"
    );
}

#[test]
fn right_on_a_nested_group_goes_into_it() {
    let mut r = review(&tx());
    select(&mut r, "  _0");
    r.handle(ButtonEvent::Open);
    let (header, rows, sel) = level(&r);
    assert!(header.starts_with("outputs›_0 "), "{header}");
    assert!(rows[0].starts_with("address: addr_"), "{}", rows[0]);
    assert!(rows[0].contains('…'));
    assert_eq!(rows[1], "lovelace: 5000000");
    assert_eq!(sel, 0);
}

#[test]
fn left_goes_back_to_the_screen_it_came_from() {
    let mut r = review(&tx());
    select(&mut r, "  _1");
    r.handle(ButtonEvent::Open);
    assert!(level(&r).0.starts_with("outputs›_1 "));
    r.handle(ButtonEvent::Back);
    let (header, rows, sel) = level(&r);
    assert!(header.starts_with("REVIEW "), "{header}");
    assert_eq!(rows[sel], "  _1");
}

#[test]
fn a_value_opens_with_its_key_above_and_the_value_indented() {
    let mut r = review(&tx());
    select(&mut r, "  _0");
    r.handle(ButtonEvent::Open);
    select(&mut r, "address: addr_");
    r.handle(ButtonEvent::Open);
    let (header, rows) = detail(&r);
    assert!(header.contains("address"), "{header}");
    assert_eq!(rows[0], "address:");
    let value: String = rows[1..].iter().map(|r| r.trim_start()).collect();
    assert_eq!(value, ADDR);
}

#[test]
fn confirm_waits_until_everything_was_shown_and_every_cut_value_read() {
    let mut r = review(&tx());
    assert_eq!(
        r.remaining(),
        4,
        "four fields inside the outputs, including one long address"
    );
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Continue);
    assert!(level(&r).0.ends_with(" left"));
    select(&mut r, "  _0");
    r.handle(ButtonEvent::Open);
    select(&mut r, "address: addr_");
    r.handle(ButtonEvent::Open);
    r.handle(ButtonEvent::Back);
    r.handle(ButtonEvent::Back);
    assert_eq!(r.remaining(), 2, "the fields of [1]");
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Continue);
    select(&mut r, "  _1");
    r.handle(ButtonEvent::Open);
    assert_eq!(r.remaining(), 0);
    assert!(level(&r).0.ends_with("done"));
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Confirmed);
}

#[test]
fn entries_never_scrolled_into_view_block_confirm() {
    let mut r = review(&thirty());
    assert_eq!(r.remaining(), 20);
    for _ in 0..29 {
        r.handle(ButtonEvent::Down);
    }
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Confirmed);
}

#[test]
fn a_multipage_value_must_be_read_to_its_last_page() {
    let value = "x".repeat(500);
    let mut r = review(&format!(r#"{{"data":"{value}"}}"#));
    r.handle(ButtonEvent::Open);
    r.handle(ButtonEvent::Back);
    assert_eq!(r.remaining(), 1, "opening without paging does not count");
    r.handle(ButtonEvent::Open);
    let mut read = String::new();
    let mut last = String::new();
    for _ in 0..10 {
        let (header, rows) = detail(&r);
        if header != last {
            read.extend(
                rows.iter()
                    .skip_while(|r| !r.starts_with(' '))
                    .map(|r| r.trim_start()),
            );
            last = header;
        }
        r.handle(ButtonEvent::Down);
    }
    assert_eq!(read, value);
    r.handle(ButtonEvent::Back);
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Confirmed);
}

#[test]
fn the_cursor_moves_through_nested_rows_and_wraps_around() {
    let mut r = review(&tx());
    r.handle(ButtonEvent::Up);
    assert_eq!(level(&r).2, 3, "onto the last nested row");
    r.handle(ButtonEvent::Down);
    assert_eq!(level(&r).2, 0);
    r.handle(ButtonEvent::Down);
    assert_eq!(level(&r).2, 2, "past the heading");
}

#[test]
fn back_at_the_root_and_confirm_in_a_value_do_nothing() {
    let mut r = review(&tx());
    assert_eq!(r.handle(ButtonEvent::Back), Outcome::Continue);
    assert!(level(&r).0.starts_with("REVIEW "));
    r.handle(ButtonEvent::Open);
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Continue);
    assert_eq!(common::shot(&r).kind, ScreenKind::Detail);
}

#[test]
fn reject_ends_the_review_from_anywhere() {
    let mut r = review(&tx());
    select(&mut r, "  _0");
    r.handle(ButtonEvent::Open);
    assert_eq!(r.handle(ButtonEvent::Reject), Outcome::Rejected);
}

#[test]
fn a_deep_branch_keeps_its_deepest_segments() {
    let mut r = review(r#"{"alpha":{"beta":{"gamma":{"delta":{"epsilon":{"v":"1"}}}}}}"#);
    select(&mut r, "  beta");
    r.handle(ButtonEvent::Open);
    select(&mut r, "  delta");
    r.handle(ButtonEvent::Open);
    let (header, rows, _) = level(&r);
    assert_eq!(header.chars().count(), 22);
    assert!(header.starts_with('…'), "{header}");
    assert!(header.contains("gamma›delta"), "{header}");
    assert_eq!(rows, vec!["epsilon", "  v: 1"]);
}

#[test]
fn a_grid_too_small_to_review_on_is_refused() {
    assert_eq!(
        at(&tx(), 15, 11).err(),
        Some(ReviewError::GridTooSmall { cols: 15, rows: 11 })
    );
    assert!(at(&tx(), 22, 3).is_err());
    assert!(at(&tx(), 16, 4).is_ok());
}

#[test]
fn an_empty_transaction_cannot_be_reviewed() {
    assert_eq!(at("[]", 22, 11).err(), Some(ReviewError::Empty));
    assert_eq!(at("{}", 22, 11).err(), Some(ReviewError::Empty));
}

#[test]
fn entry_bits_too_few_are_refused() {
    let text = tx();
    let need = state_bytes(text.len());
    let mut bits = vec![0u8; need - 1];
    assert_eq!(
        Review::new(&text, 22, 11, &mut bits).err(),
        Some(ReviewError::BitsTooShort { need })
    );
}

#[test]
fn nested_groups_show_just_their_key() {
    let r = review(r#"{"g":{"a":[1,2],"b":{"x":1}}}"#);
    let (_, rows, sel) = level(&r);
    assert_eq!(rows, vec!["g", "  a", "  b"]);
    assert_eq!(
        sel, 1,
        "the cursor starts on the first entry, not the heading"
    );
}

#[test]
fn characters_outside_printable_ascii_are_spelled_out() {
    let r = review(r#"{"name":"東西","tab":"a\tb"}"#);
    assert_eq!(
        level(&r).1,
        vec![r"name: \u{6771}\u{897f}", r"tab: a\u{9}b"]
    );
}

#[test]
fn a_long_key_is_shown_in_full_in_the_value_page() {
    let key = "k".repeat(40);
    let mut r = review(&format!(r#"{{"{key}":"v"}}"#));
    r.handle(ButtonEvent::Open);
    let (_, rows) = detail(&r);
    let shown: String = rows
        .iter()
        .take_while(|r| !r.starts_with(' '))
        .cloned()
        .collect();
    assert_eq!(shown, format!("{key}:"));
}

#[test]
fn a_group_with_a_cut_name_shows_its_full_name_before_its_entries() {
    let policy = "f0ff48bbb7bbe9d59a40f1ce90e9e9d0ff5002ec48f232b49ca0fb9a";
    let mut r = review(&format!(r#"{{"assets":{{"{policy}":{{"tok":"1"}}}}}}"#));
    let (_, rows, _) = level(&r);
    assert_eq!(rows[0], "assets");
    assert!(
        rows[1].starts_with("  ") && rows[1].contains('…'),
        "{}",
        rows[1]
    );
    assert_eq!(r.remaining(), 2, "the cut name, and tok inside");
    r.handle(ButtonEvent::Open); // first: the full name
    let (_, page) = detail(&r);
    assert_eq!(page.concat(), policy);
    assert_eq!(r.remaining(), 1);
    r.handle(ButtonEvent::Open); // then: its entries
    let (header, rows, _) = level(&r);
    assert!(header.contains('…'), "{header}");
    assert_eq!(rows, vec!["tok: 1"]);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn list_items_are_numbered_with_an_underscore() {
    let r = review(r#"{"xs":["a","b"]}"#);
    assert_eq!(level(&r).1, vec!["xs", "  _0: a", "  _1: b"]);
}

#[test]
fn a_heading_whose_name_is_cut_still_takes_the_cursor() {
    let r = review(&format!(r#"{{"{}":{{"a":"1"}}}}"#, "h".repeat(30)));
    let (_, rows, sel) = level(&r);
    assert!(rows[sel].contains('…'), "{}", rows[sel]);
}

#[test]
fn a_literal_backslash_cannot_pass_for_an_escape() {
    let tab = review(r#"{"m":"a\tb"}"#);
    let text = review(r#"{"m":"a\\u{9}b"}"#);
    assert_eq!(level(&tab).1, vec![r"m: a\u{9}b"]);
    assert_eq!(level(&text).1, vec![r"m: a\\u{9}b"]);
}

#[test]
fn a_blank_transaction_shows_something_to_read() {
    let r = review(r#"" ""#);
    assert_eq!(level(&r).1, vec![r#"" ""#]);
}

#[test]
fn holding_stops_at_the_ends_and_a_fresh_press_wraps() {
    let mut r = review(&tx());
    for _ in 0..10 {
        r.handle(ButtonEvent::DownHeld);
    }
    let (_, rows, sel) = level(&r);
    assert_eq!(rows[sel], "  _1", "held: stops on the last row");
    r.handle(ButtonEvent::Down);
    let (_, rows, sel) = level(&r);
    assert_eq!(rows[sel], "fee: 171485", "a fresh press wraps");
    r.handle(ButtonEvent::UpHeld);
    let (_, rows, sel) = level(&r);
    assert_eq!(rows[sel], "fee: 171485", "held: stops on the first row");
    r.handle(ButtonEvent::Up);
    let (_, rows, sel) = level(&r);
    assert_eq!(rows[sel], "  _1", "a fresh press wraps");
}

#[test]
fn held_up_and_down_turn_pages_like_presses() {
    let mut r = review(&format!(r#"{{"d":"{}"}}"#, "x".repeat(500)));
    r.handle(ButtonEvent::Open);
    let first = detail(&r).0;
    r.handle(ButtonEvent::DownHeld);
    assert_ne!(detail(&r).0, first);
    r.handle(ButtonEvent::UpHeld);
    assert_eq!(detail(&r).0, first);
}

#[test]
fn moving_up_from_the_bottom_moves_the_cursor_not_the_list() {
    let mut r = review(&thirty());
    r.handle(ButtonEvent::Up); // wraps to the last row
    let (_, before, sel) = level(&r);
    assert_eq!(before[sel], "k: 29");
    r.handle(ButtonEvent::Up);
    r.handle(ButtonEvent::Up);
    let (_, after, sel) = level(&r);
    assert_eq!(
        after, before,
        "the window stays while the cursor is inside it"
    );
    assert_eq!(after[sel], "k: 27");
}

#[test]
fn scrolling_up_into_a_group_shows_its_heading() {
    let mut r = review(
        r#"{"a":"1","b":"2","c":"3","d":"4","e":"5","f":"6","g":"7","h":"8","list":["x","y"],"z":"9"}"#,
    );
    r.handle(ButtonEvent::Up); // wraps to the bottom: z
    for _ in 0..2 {
        r.handle(ButtonEvent::Up); // _1, then _0 of list
    }
    let (_, rows, sel) = level(&r);
    assert_eq!(rows[sel], "  _0: x");
    assert_eq!(rows[sel - 1], "list", "the heading above stays in view");
}

fn row<'a>(rows: &'a [(String, bool, bool)], text: &str) -> &'a (String, bool, bool) {
    rows.iter().find(|r| r.0.starts_with(text)).unwrap()
}

#[test]
fn five_on_a_branch_accepts_it_at_once() {
    let mut r = review(&tx());
    let before = r.remaining();
    select(&mut r, "  _1");
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Continue);
    assert_eq!(common::shot(&r).kind, ScreenKind::Overview, "no question");
    assert_eq!(
        r.remaining(),
        before - 2,
        "the two fields of _1 no longer block"
    );
    let m = marks(&r);
    let (_, pending, waived) = row(&m, "  _1");
    assert!(*waived && !*pending);
}

#[test]
fn five_again_undoes_it() {
    let mut r = review(&tx());
    let before = r.remaining();
    select(&mut r, "  _1");
    r.handle(ButtonEvent::Confirm);
    r.handle(ButtonEvent::Confirm);
    assert_eq!(r.remaining(), before);
    let m = marks(&r);
    let (_, pending, waived) = row(&m, "  _1");
    assert!(!*waived && *pending);
}

#[test]
fn approval_after_accepting_says_how_many_branches_were_accepted() {
    let mut r = review(&tx());
    for branch in ["  _0", "  _1"] {
        select(&mut r, branch);
        r.handle(ButtonEvent::Confirm);
    }
    assert_eq!(r.remaining(), 0);
    let (header, _, _) = level(&r);
    assert!(header.ends_with(" 2 waived"), "{header}");
    select(&mut r, "fee");
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Confirmed);
}

#[test]
fn five_on_a_cut_value_accepts_it_and_again_undoes_it() {
    let mut r = review(&tx());
    select(&mut r, "  _1");
    r.handle(ButtonEvent::Open);
    r.handle(ButtonEvent::Back);
    select(&mut r, "  _0");
    r.handle(ButtonEvent::Open);
    let before = r.remaining();
    select(&mut r, "address: addr_");
    r.handle(ButtonEvent::Confirm);
    assert_eq!(
        r.remaining(),
        before - 1,
        "the cut address no longer blocks"
    );
    let m = marks(&r);
    let (_, pending, waived) = row(&m, "address");
    assert!(*waived && !*pending);
    r.handle(ButtonEvent::Confirm);
    assert_eq!(r.remaining(), before);
}

#[test]
fn five_on_a_value_already_shown_accepts_nothing() {
    let mut r = review(&tx());
    select(&mut r, "fee");
    let before = r.remaining();
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Continue);
    assert_eq!(r.remaining(), before);
    assert!(!marks(&r)[0].2);
}

#[test]
fn a_branch_already_read_is_not_accepted() {
    let mut r = review(&tx());
    select(&mut r, "  _1");
    r.handle(ButtonEvent::Open);
    r.handle(ButtonEvent::Back);
    let before = r.remaining();
    r.handle(ButtonEvent::Confirm);
    assert_eq!(r.remaining(), before);
    let m = marks(&r);
    assert!(!row(&m, "  _1").2);
}

#[test]
fn six_still_rejects() {
    let mut r = review(&tx());
    select(&mut r, "  _1");
    r.handle(ButtonEvent::Confirm);
    assert_eq!(r.handle(ButtonEvent::Reject), Outcome::Rejected);
}

#[test]
fn the_guided_reading_shows_every_page_of_what_is_left_then_stops() {
    let address = "x".repeat(500);
    let mut r = review(&format!(
        r#"{{"outputs":[{{"address":"{address}","amount":"2 ADA"}}]}}"#
    ));
    let mut shown = String::new();
    let mut page = r.first_unread();
    while let Some(p) = page {
        let s = common::unread_shot(&r, &p);
        assert!(s.header.ends_with(" #5 next"), "{}", s.header);
        shown.extend(s.rows.iter().map(|(t, _)| t.trim_start()));
        page = r.advance_unread(p);
    }
    assert_eq!(shown, format!("address:{address}amount:2 ADA"));
    assert_eq!(r.remaining(), 0);
}
