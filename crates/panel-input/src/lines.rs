//! The controls as a sampler records them: a queue of level changes, each
//! stamped with the millisecond it was read, turned into the edges the
//! press qualifier takes and the readings the PIN's settling rule takes.
//!
//! The source keeps its own clock, moved only by the changes it hands out
//! and by the waits its users ask for, never by the time they spend
//! between two calls (drawing a page). So it decides exactly what the same
//! code decides on the same changes when drawing takes no time; drawing
//! only delays when a decision is acted on.
use crate::press::{Edge, EdgeSource};
use crate::settle::Settle;
use core::ops::ControlFlow;
use core::time::Duration;

/// The levels of the controls from a millisecond on: bit `n` set while
/// line `n` is down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub at: u32,
    pub levels: u8,
}

/// What a sampler offers the source.
pub trait Changes {
    /// The oldest change not yet taken.
    fn take(&mut self) -> Option<Change>;
    /// The last millisecond whose changes have all been recorded: read
    /// before taking, it guarantees no change at or before it is still to
    /// come.
    fn wall(&mut self) -> u32;
    /// The millisecond after which time stops (a replayed trace's end).
    fn end(&self) -> Option<u32>;
    /// The levels the sampler reads now.
    fn levels(&mut self) -> u8;
    /// Changes the sampler dropped since the last call (its queue full).
    fn lost(&mut self) -> u32;
}

/// A replayed trace is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended;

/// Changes held between the sampler and the qualifiers.
pub const BUFFER: usize = 512;

pub struct Source<C> {
    changes: C,
    now: u32,
}

impl<C: Changes> Source<C> {
    /// A source whose clock starts at `now` with `levels` down.
    pub fn new(changes: C, levels: u8, now: u32) -> Self {
        let _ = levels;
        Self { changes, now }
    }

    pub fn changes(&mut self) -> &mut C {
        &mut self.changes
    }

    /// The source's clock, in milliseconds.
    pub fn now_ms(&self) -> u32 {
        self.now
    }

    /// Move the clock on: a wait the caller asks for.
    pub fn advance(&mut self, by: Duration) {
        let _ = by;
    }

    /// The levels at the source's clock.
    pub fn levels_now(&mut self) -> Result<u8, Ended> {
        Err(Ended)
    }

    /// Forget every change up to the clock: a new screen reads the
    /// controls as they are, not what happened before it.
    pub fn skip_to_now(&mut self) -> Result<u8, Ended> {
        Err(Ended)
    }

    /// Changes dropped, here or by the sampler, and the most held at once.
    pub fn overflow(&self) -> u32 {
        0
    }

    pub fn deepest(&self) -> usize {
        0
    }

    /// Zero every change held: after a PIN entry.
    pub fn clear(&mut self) {}

    /// Feed `settle` from the changes, as they happen: at each change the
    /// previous levels at its millisecond and the new ones; with no change,
    /// the levels at the moment they would pass. Hands each reading passed
    /// on to `f` with its time, until `f` breaks.
    pub fn feed_settled<T>(
        &mut self,
        settle: &mut Settle,
        f: impl FnMut(u32, u8) -> ControlFlow<T>,
    ) -> Result<T, Ended> {
        let _ = (settle, f);
        Err(Ended)
    }

    /// Feed `settle` by polling every `period`, as the Pi does.
    pub fn feed_polled<T>(
        &mut self,
        settle: &mut Settle,
        period: Duration,
        f: impl FnMut(u32, u8) -> ControlFlow<T>,
    ) -> Result<T, Ended> {
        let _ = (settle, period, f);
        Err(Ended)
    }
}

impl<C: Changes> EdgeSource for Source<C> {
    type Error = Ended;

    fn now(&mut self) -> Result<Duration, Ended> {
        Ok(Duration::from_millis(self.now.into()))
    }

    fn edge_within(&mut self, timeout: Duration) -> Result<Option<Edge>, Ended> {
        let _ = timeout;
        Err(Ended)
    }

    fn released(&mut self) -> Result<bool, Ended> {
        Err(Ended)
    }

    fn pressed(&mut self, line: u8) -> Result<bool, Ended> {
        let _ = line;
        Err(Ended)
    }
}

#[cfg(test)]
mod tests;
