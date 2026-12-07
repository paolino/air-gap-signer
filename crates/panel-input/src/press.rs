//! Turning switch edges into review events: the Pi's qualifier.
use core::time::Duration;
use review_model::ButtonEvent;

pub use crate::{CENTRE, CONFIRM, DOWN, LEFT, MODE, RIGHT, UP};

pub const SETTLE: Duration = Duration::from_millis(100);
pub const DEBOUNCE: Duration = Duration::from_millis(20);
pub const POLL: Duration = Duration::from_millis(10);
pub const REPEAT_DELAY: Duration = Duration::from_millis(400);
pub const REPEAT_EVERY: Duration = Duration::from_millis(120);

/// The six mapped lines.
pub const LINES: [u8; 6] = [UP, RIGHT, DOWN, LEFT, MODE, CONFIRM];

pub fn event_for(_line: u8) -> Option<ButtonEvent> {
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub line: u8,
    pub down: bool,
    pub at: Duration,
}

pub trait EdgeSource {
    type Error;
    fn now(&mut self) -> Result<Duration, Self::Error>;
    fn edge_within(&mut self, timeout: Duration) -> Result<Option<Edge>, Self::Error>;
    fn released(&mut self) -> Result<bool, Self::Error>;
    fn pressed(&mut self, line: u8) -> Result<bool, Self::Error>;
}

#[derive(Clone, Copy, Debug)]
pub struct Held {
    line: u8,
    delay: Duration,
}

pub fn wait_with_repeat<S: EdgeSource>(
    source: &mut S,
    _held: &mut Option<Held>,
    _settle: impl FnOnce(&mut S, Duration),
) -> Result<ButtonEvent, S::Error> {
    source.edge_within(Duration::ZERO)?;
    Ok(ButtonEvent::Reject)
}

#[cfg(test)]
mod tests;
