//! The button sequences the equivalence test and the board run drive, the
//! same on both: every row of every level opened, every pending row
//! accepted and undone, every group entered, the guided reading, the ends
//! of a review, and seeded random presses.

use core::fmt::Write as _;

use crate::{ButtonEvent, Outcome, Review, ReviewError, UnreadPage};

/// One run on a fresh review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scenario {
    /// Every level walked, then #5 with nothing left.
    Full,
    /// Reject on the first level.
    RejectFromLevel,
    /// Reject on the first value's page.
    RejectFromPage,
    /// #5 on every pending row of the first level, then #5 again.
    AcceptAllThenConfirm,
    /// The guided reading, from the start.
    Guided,
    /// The first half of the first level walked, its first pending row
    /// accepted, then the guided reading.
    PartlyThenGuided,
    /// Seeded random presses, Reject excluded.
    Random,
}

/// What the walk did to the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The fresh review, before any press.
    Start,
    Press(ButtonEvent),
    FirstUnread,
    AdvanceUnread,
}

/// Sees every step of a walk.
pub trait Observer {
    /// A fresh review starts.
    fn start(&mut self, scenario: Scenario);
    /// Just before `step` is applied (to time it).
    fn before(&mut self, _step: Step) {}
    /// After `step`; `review` is in its new state. `unread` is the guided
    /// reading's page after `FirstUnread` and `AdvanceUnread`.
    fn after(&mut self, review: &Review, step: Step, outcome: Outcome, unread: Option<&UnreadPage>);
}

/// What the walks did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub steps: u64,
    /// The random walk stopped at a #5 that undoes an accepted entry
    /// with an accepted ancestor or descendant.
    pub random_stopped: bool,
}

/// How long the open-ended scenarios run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Presses of the random walk.
    pub random_events: u32,
    /// Pages of each guided reading, at most.
    pub guided_pages: u32,
}

/// The limits the board runs with, and the host report it is compared
/// with: the guided reading finds each page's entry from the start of the
/// text, so all of it, twice, would take the board hours on the largest
/// reviews. The equivalence test reads every page.
pub const BOARD: Limits = Limits {
    random_events: 1_000,
    guided_pages: 200,
};

/// Run every [`Scenario`] on `text`, each on a fresh review.
pub fn every_scenario(
    text: &str,
    cols: usize,
    rows: usize,
    bits: &mut [u8],
    seed: u64,
    limits: Limits,
    observer: &mut impl Observer,
) -> Result<Tally, ReviewError> {
    let mut d = Driver {
        observer,
        tally: Tally::default(),
    };
    for scenario in [
        Scenario::Full,
        Scenario::RejectFromLevel,
        Scenario::RejectFromPage,
        Scenario::AcceptAllThenConfirm,
        Scenario::Guided,
        Scenario::PartlyThenGuided,
        Scenario::Random,
    ] {
        d.observer.start(scenario);
        let mut r = Review::new(text, cols, rows, &mut *bits)?;
        d.step(&r, Step::Start, Outcome::Continue, None);
        match scenario {
            Scenario::Full => {
                d.level(&mut r, None, &mut false);
                d.press(&mut r, Confirm);
            }
            Scenario::RejectFromLevel => {
                d.press(&mut r, Reject);
            }
            Scenario::RejectFromPage => {
                for _ in 0..=crate::MAX_DEPTH {
                    let level = r.level();
                    d.press(&mut r, Open);
                    if r.detail().is_some() || r.level() == level {
                        break;
                    }
                }
                d.press(&mut r, Reject);
            }
            Scenario::AcceptAllThenConfirm => {
                loop {
                    let index = r.cursor_index();
                    if r.selected_pending() {
                        d.press(&mut r, Confirm);
                    }
                    d.press(&mut r, Down);
                    if r.cursor_index() <= index {
                        break;
                    }
                }
                d.press(&mut r, Confirm);
            }
            Scenario::Guided => d.guided(&mut r, limits.guided_pages),
            Scenario::PartlyThenGuided => {
                let half = (r.stops_in_level() / 2).max(1);
                d.level(&mut r, Some(half), &mut true);
                d.guided(&mut r, limits.guided_pages);
            }
            Scenario::Random => {
                let mut x = seed | 1;
                for _ in 0..limits.random_events {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    let event = RANDOM[(x >> 33) as usize % RANDOM.len()];
                    if event == Confirm && r.would_undo_nested() {
                        d.tally.random_stopped = true;
                        break;
                    }
                    d.press(&mut r, event);
                }
            }
        }
    }
    Ok(d.tally)
}

use ButtonEvent::*;

/// The presses of a random walk: every one but Reject, which ends it.
const RANDOM: [ButtonEvent; 8] = [Confirm, Up, Down, UpHeld, DownHeld, Open, Back, Mode];

struct Driver<'o, O: Observer> {
    observer: &'o mut O,
    tally: Tally,
}

impl<O: Observer> Driver<'_, O> {
    fn step(&mut self, r: &Review, step: Step, outcome: Outcome, unread: Option<&UnreadPage>) {
        self.tally.steps += 1;
        self.observer.after(r, step, outcome, unread);
    }

    fn press(&mut self, r: &mut Review, event: ButtonEvent) {
        self.observer.before(Step::Press(event));
        let outcome = r.handle(event);
        self.step(r, Step::Press(event), outcome, None);
    }

    fn guided(&mut self, r: &mut Review, pages: u32) {
        self.observer.before(Step::FirstUnread);
        let mut page = r.first_unread();
        self.step(r, Step::FirstUnread, Outcome::Continue, page.as_ref());
        for _ in 0..pages {
            let Some(p) = page else { break };
            self.observer.before(Step::AdvanceUnread);
            page = r.advance_unread(p);
            self.step(r, Step::AdvanceUnread, Outcome::Continue, page.as_ref());
        }
    }

    /// Every row the cursor stops on in the level shown (the first
    /// `limit`, if given): accepted and undone if pending (only accepted,
    /// for the first one, if `accept_first`), then opened; then the held
    /// and wrapping presses.
    fn level(&mut self, r: &mut Review, limit: Option<u32>, accept_first: &mut bool) {
        let mut visited = 0;
        loop {
            if limit.is_some_and(|l| visited >= l) {
                return;
            }
            visited += 1;
            let index = r.cursor_index();
            if r.selected_pending() {
                self.press(r, Confirm);
                if *accept_first {
                    *accept_first = false;
                } else {
                    self.press(r, Confirm);
                }
            }
            self.open(r);
            self.press(r, Down);
            if r.cursor_index() <= index {
                break;
            }
        }
        if limit.is_none() {
            let mut at = r.cursor_index();
            loop {
                self.press(r, DownHeld);
                if r.cursor_index() == at {
                    break;
                }
                at = r.cursor_index();
            }
            self.press(r, Down);
            self.press(r, UpHeld);
            self.press(r, Up);
            self.press(r, Down);
        }
    }

    /// Open the selected row: page a value through, go into a group (by
    /// its name first when the name is cut).
    fn open(&mut self, r: &mut Review) {
        let level = r.level();
        self.press(r, Open);
        if r.level() > level {
            self.inside(r);
            return;
        }
        let Some((_, pages)) = r.detail() else {
            return;
        };
        if !r.selected_expandable() {
            self.page_through(r);
            self.press(r, Back);
            return;
        }
        if pages > 1 {
            // Into the group before its name was read to its end, then
            // back for the name, read in full, and in again.
            self.press(r, Open);
            self.inside(r);
            self.press(r, Open);
            if r.detail().is_some() {
                self.page_through(r);
                while r.detail().is_some_and(|(p, n)| p + 1 < n) {
                    self.press(r, Down);
                }
            }
            if r.selected_expandable() {
                self.press(r, Open);
                self.press(r, Back);
            }
        } else {
            self.page_through(r);
            self.press(r, Open);
            self.inside(r);
        }
    }

    /// Walk the level just entered, then go back.
    fn inside(&mut self, r: &mut Review) {
        self.level(r, None, &mut false);
        self.press(r, Back);
    }

    fn page_through(&mut self, r: &mut Review) {
        let page = |r: &Review| r.detail().unwrap_or((0, 1));
        while page(r).0 + 1 < page(r).1 {
            self.press(r, Down);
        }
        while page(r).0 > 0 {
            self.press(r, Up);
        }
        while page(r).0 + 1 < page(r).1 {
            self.press(r, DownHeld);
        }
        self.press(r, DownHeld);
        while page(r).0 > 0 {
            self.press(r, UpHeld);
        }
        self.press(r, UpHeld);
    }
}

/// Takes the bytes of a [`Transcript`].
pub trait Bytes {
    fn bytes(&mut self, b: &[u8]);
}

/// Writes every scenario, step and screen of a walk as lines of text, the
/// same on the host and on the board, so that the two compare by digest
/// or by `diff`:
///
/// ```text
/// SCENARIO Full
/// STEP Press(Down) Continue left=3
/// Overview
/// H|REVIEW          3 left
/// R s..|fee: 0.170000 ADA
/// ```
///
/// A row's marks are `s` selected, `p` pending, `w` waived, `.` for each
/// one unset; a page of a value in full is `Detail` with rows `R ...|`.
pub struct Transcript<'a, B: Bytes> {
    pub out: &'a mut B,
}

impl<B: Bytes> core::fmt::Write for Transcript<'_, B> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.out.bytes(s.as_bytes());
        Ok(())
    }
}

impl<B: Bytes> Observer for Transcript<'_, B> {
    fn start(&mut self, scenario: Scenario) {
        let _ = writeln!(self, "SCENARIO {scenario:?}");
    }

    fn after(
        &mut self,
        review: &Review,
        step: Step,
        outcome: Outcome,
        unread: Option<&UnreadPage>,
    ) {
        let _ = writeln!(
            self,
            "STEP {step:?} {outcome:?} left={}",
            review.remaining()
        );
        match unread {
            Some(page) => review.unread_view(page, self),
            None => review.view(self),
        }
    }
}

impl<B: Bytes> crate::Screen for Transcript<'_, B> {
    fn begin(&mut self, kind: crate::ScreenKind) {
        let _ = writeln!(self, "{kind:?}");
    }
    fn begin_row(&mut self, m: crate::RowMarks) {
        if m.header {
            self.out.bytes(b"H|");
        } else {
            let mark = |on: bool, c: u8| if on { c } else { b'.' };
            self.out.bytes(&[
                b'R',
                b' ',
                mark(m.selected, b's'),
                mark(m.pending, b'p'),
                mark(m.waived, b'w'),
                b'|',
            ]);
        }
    }
    fn text(&mut self, piece: &str) {
        self.out.bytes(piece.as_bytes());
    }
    fn end_row(&mut self) {
        self.out.bytes(b"\n");
    }
}

/// Passes on only the steps of one scenario.
pub struct Only<'a, O: Observer> {
    pub scenario: Scenario,
    pub inner: &'a mut O,
    current: Option<Scenario>,
}

impl<'a, O: Observer> Only<'a, O> {
    pub fn new(scenario: Scenario, inner: &'a mut O) -> Self {
        Self {
            scenario,
            inner,
            current: None,
        }
    }
}

impl<O: Observer> Observer for Only<'_, O> {
    fn start(&mut self, scenario: Scenario) {
        self.current = Some(scenario);
        if scenario == self.scenario {
            self.inner.start(scenario);
        }
    }

    fn after(
        &mut self,
        review: &Review,
        step: Step,
        outcome: Outcome,
        unread: Option<&UnreadPage>,
    ) {
        if self.current == Some(self.scenario) {
            self.inner.after(review, step, outcome, unread);
        }
    }
}

/// Passes a transcript on with every character outside ASCII (`…`, `›`)
/// spelled `\u{hex}`, so that printed pages survive a byte channel that
/// may split a character between two reads (the board's debug channel).
pub struct Ascii<'a, B: Bytes>(pub &'a mut B);

impl<B: Bytes> Bytes for Ascii<'_, B> {
    fn bytes(&mut self, b: &[u8]) {
        let Ok(s) = core::str::from_utf8(b) else {
            return self.0.bytes(b);
        };
        for piece in s.split_inclusive(|c: char| !c.is_ascii()) {
            match piece.char_indices().last() {
                Some((i, c)) if !c.is_ascii() => {
                    self.0.bytes(&piece.as_bytes()[..i]);
                    let mut hex = [0u8; 16];
                    let mut w = Cursor {
                        buf: &mut hex,
                        len: 0,
                    };
                    let _ = write!(w, "\\u{{{:x}}}", c as u32);
                    let len = w.len;
                    self.0.bytes(&hex[..len]);
                }
                _ => self.0.bytes(piece.as_bytes()),
            }
        }
    }
}

/// Formats into a fixed buffer.
struct Cursor<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl core::fmt::Write for Cursor<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.len + s.len();
        self.buf
            .get_mut(self.len..end)
            .ok_or(core::fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}
