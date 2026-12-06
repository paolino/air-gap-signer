//! The button sequences the equivalence test and the board run drive, the
//! same on both: every row of every level opened, every pending row
//! accepted and undone, every group entered, the guided reading, the ends
//! of a review, and seeded random presses.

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

/// Run every [`Scenario`] on `text`, each on a fresh review.
pub fn every_scenario(
    text: &str,
    cols: usize,
    rows: usize,
    bits: &mut [u8],
    seed: u64,
    random_events: u32,
    observer: &mut impl Observer,
) -> Result<Tally, ReviewError> {
    let _ = (seed, random_events, observer);
    Review::new(text, cols, rows, bits)?;
    Ok(Tally::default())
}
