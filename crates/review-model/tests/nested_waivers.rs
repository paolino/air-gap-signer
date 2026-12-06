//! Two accepted branches, one inside the other, undone in either order:
//! the screens the design states (docs/dev/shared-review-model.md, "What
//! changes on screen"). Before this crate the first order let a value
//! count as read without being shown (issue 77), and the second drew an
//! accepted value as not waived.

mod common;
mod oracle;

use common::{shot, Shot};
use review_model::{state_bytes, ButtonEvent, Outcome, Review};

fn text() -> String {
    format!(
        r#"{{"o":{{"h":{{"a":{{"x":"X{}","y":"Y{}"}}}}}}}}"#,
        "x".repeat(60),
        "y".repeat(60)
    )
}

fn status(s: &Shot) -> String {
    let branch = s.header.split_whitespace().next().unwrap().to_string();
    s.header[branch.len()..].trim().to_string()
}

/// `(pending, waived)` of the row whose text, trimmed, starts with `name`.
fn marks(s: &Shot, name: &str) -> (bool, bool) {
    let (_, m) = s
        .rows
        .iter()
        .find(|(t, _)| t.trim_start().starts_with(name))
        .unwrap_or_else(|| panic!("no row {name} in {s:#?}"));
    (m.pending, m.waived)
}

const P: (bool, bool) = (true, false);
const W: (bool, bool) = (false, true);
const PW: (bool, bool) = (true, true);
const NONE: (bool, bool) = (false, false);

fn select(r: &mut Review, name: &str) {
    for _ in 0..10 {
        let s = shot(r);
        if s.rows
            .iter()
            .any(|(t, m)| m.selected && t.trim_start().starts_with(name))
        {
            return;
        }
        r.handle(ButtonEvent::Down);
    }
    panic!("cannot select {name}: {:#?}", shot(r));
}

fn read_in_full(r: &mut Review, name: &str) {
    select(r, name);
    r.handle(ButtonEvent::Open);
    for _ in 0..5 {
        r.handle(ButtonEvent::DownHeld);
    }
    r.handle(ButtonEvent::Back);
}

/// Accept `x`, then `h`, and stand inside `h`.
fn common_start(r: &mut Review) {
    select(r, "h");
    r.handle(ButtonEvent::Open);
    let s = shot(r);
    assert_eq!(status(&s), "2 left");
    assert_eq!([marks(&s, "a"), marks(&s, "x"), marks(&s, "y")], [P, P, P]);
    select(r, "x");
    assert_eq!(r.handle(ButtonEvent::Confirm), Outcome::Continue);
    let s = shot(r);
    assert_eq!(status(&s), "1 left");
    assert_eq!([marks(&s, "a"), marks(&s, "x"), marks(&s, "y")], [P, W, P]);
    r.handle(ButtonEvent::Back);
    r.handle(ButtonEvent::Confirm);
    assert_eq!(status(&shot(r)), "2 waived");
    r.handle(ButtonEvent::Open);
    let s = shot(r);
    assert_eq!(status(&s), "2 waived");
    assert_eq!([marks(&s, "a"), marks(&s, "x"), marks(&s, "y")], [W, W, W]);
}

#[test]
fn undoing_the_inner_then_the_outer_leaves_the_inner_value_to_read() {
    let text = text();
    let mut bits = vec![0; state_bytes(text.len())];
    let mut r = Review::new(&text, 22, 11, &mut bits).unwrap();
    common_start(&mut r);

    select(&mut r, "x");
    r.handle(ButtonEvent::Confirm); // undo x: h still covers it
    let s = shot(&r);
    assert_eq!(status(&s), "1 waived");
    assert_eq!([marks(&s, "a"), marks(&s, "x"), marks(&s, "y")], [W, W, W]);
    assert_eq!(r.remaining(), 0);

    r.handle(ButtonEvent::Back);
    r.handle(ButtonEvent::Confirm); // undo h
    let s = shot(&r);
    assert_eq!(status(&s), "2 left");
    assert_eq!(marks(&s, "h"), P);

    r.handle(ButtonEvent::Open);
    let s = shot(&r);
    assert_eq!(status(&s), "2 left");
    assert_eq!([marks(&s, "a"), marks(&s, "x"), marks(&s, "y")], [P, P, P]);

    read_in_full(&mut r, "y");
    let s = shot(&r);
    assert_eq!(status(&s), "1 left");
    assert_eq!(marks(&s, "x"), P);
    assert_eq!(
        r.handle(ButtonEvent::Confirm),
        Outcome::Continue,
        "x's value was never shown in full"
    );
    assert_eq!(r.remaining(), 1);
}

#[test]
fn undoing_the_outer_first_keeps_the_inner_drawn_waived() {
    let text = text();
    let mut bits = vec![0; state_bytes(text.len())];
    let mut r = Review::new(&text, 22, 11, &mut bits).unwrap();
    common_start(&mut r);

    r.handle(ButtonEvent::Back);
    r.handle(ButtonEvent::Confirm); // undo h; x stays accepted
    let s = shot(&r);
    assert_eq!(status(&s), "1 left");
    assert_eq!(marks(&s, "h"), P);

    r.handle(ButtonEvent::Open);
    let s = shot(&r);
    assert_eq!(status(&s), "1 left");
    assert_eq!([marks(&s, "a"), marks(&s, "x"), marks(&s, "y")], [P, W, P]);

    read_in_full(&mut r, "y");
    let s = shot(&r);
    assert_eq!(status(&s), "1 waived");
    assert_eq!(marks(&s, "x"), W);

    select(&mut r, "x");
    r.handle(ButtonEvent::Confirm); // undo x
    let s = shot(&r);
    assert_eq!(status(&s), "1 left");
    assert_eq!(marks(&s, "x"), P);
}

/// The same two sequences on the review the Pi showed before, as the
/// design's tables state them: the defects this crate does not carry over.
#[test]
fn before_this_crate_both_orders_went_wrong() {
    use common::{oracle_event, oracle_shot};
    let text = text();
    let mut r = common::oracle_review(&text, 22, 11).unwrap();
    let press = |r: &mut oracle::review::Review, events: &[ButtonEvent]| {
        for e in events {
            r.handle(oracle_event(*e));
        }
        oracle_shot(r.view())
    };
    use ButtonEvent::*;
    // Open h, accept x, Back, accept h, Open h, undo x.
    let s = press(&mut r, &[Open, Confirm, Back, Confirm, Open, Confirm]);
    assert_eq!(status(&s), "1 left");
    assert_eq!([marks(&s, "a"), marks(&s, "x"), marks(&s, "y")], [PW, P, W]);
    // Back, undo h, Open h: x counts as read.
    let s = press(&mut r, &[Back, Confirm, Open]);
    assert_eq!(
        [marks(&s, "a"), marks(&s, "x"), marks(&s, "y")],
        [P, NONE, P]
    );
    // Read y in full: nothing is left and #5 approves.
    let s = press(&mut r, &[Down, Open, DownHeld, DownHeld, DownHeld, Back]);
    assert_eq!(status(&s), "done");
    assert_eq!(
        r.handle(oracle_event(Confirm)),
        oracle::review::Outcome::Confirmed
    );
}
