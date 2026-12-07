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

/// Every mapped line.
const MAPPED: u8 = {
    let mut m = 0;
    let mut i = 0;
    while i < crate::press::LINES.len() {
        m |= 1 << crate::press::LINES[i];
        i += 1;
    }
    m
};

fn ms(d: Duration) -> u32 {
    u32::try_from(d.as_millis()).unwrap_or(u32::MAX)
}

fn duration(at: u32) -> Duration {
    Duration::from_millis(at.into())
}

pub struct Source<C> {
    changes: C,
    now: u32,
    /// The levels after the last change taken.
    taken: u8,
    held: [Change; BUFFER],
    head: usize,
    len: usize,
    /// Lines of the last change taken still to be handed out as edges.
    split: u8,
    split_at: u32,
    split_levels: u8,
    overflow: u32,
    deepest: usize,
}

impl<C: Changes> Source<C> {
    /// A source whose clock starts at `now` with `levels` down.
    pub fn new(changes: C, levels: u8, now: u32) -> Self {
        Self {
            changes,
            now,
            taken: levels,
            held: [Change::default(); BUFFER],
            head: 0,
            len: 0,
            split: 0,
            split_at: 0,
            split_levels: 0,
            overflow: 0,
            deepest: 0,
        }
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
        self.now = self.now.saturating_add(ms(by));
    }

    /// Changes dropped, here or by the sampler.
    pub fn overflow(&self) -> u32 {
        self.overflow
    }

    /// The most changes held at once.
    pub fn deepest(&self) -> usize {
        self.deepest
    }

    fn front(&self) -> Option<Change> {
        (self.len > 0).then(|| self.held[self.head])
    }

    /// Take the oldest change held, zeroing its slot.
    fn pop(&mut self) -> Option<Change> {
        let c = self.front()?;
        self.held[self.head] = Change::default();
        self.head = (self.head + 1) % BUFFER;
        self.len -= 1;
        Some(c)
    }

    /// Move what the sampler recorded into the source. If anything was
    /// lost, start again from the levels as they are: an edge may be
    /// missing, so the qualifiers must see all controls released again
    /// before they accept anything, and they will, since they re-arm on the
    /// levels, not on the edges.
    fn pull(&mut self) {
        let lost = self.changes.lost();
        if lost > 0 {
            self.resync(lost);
        }
        while let Some(c) = self.changes.take() {
            if self.len == BUFFER {
                self.resync(1);
                continue;
            }
            self.held[(self.head + self.len) % BUFFER] = c;
            self.len += 1;
            self.deepest = self.deepest.max(self.len);
        }
    }

    fn resync(&mut self, lost: u32) {
        self.overflow = self.overflow.saturating_add(lost);
        while self.pop().is_some() {}
        while self.changes.take().is_some() {}
        self.split = 0;
        self.taken = self.changes.levels();
        self.now = self.now.max(self.changes.wall());
    }

    /// Wait until every change up to `t` has been recorded.
    fn reach(&mut self, t: u32) -> Result<(), Ended> {
        loop {
            let wall = self.changes.wall();
            self.pull();
            if wall >= t {
                return Ok(());
            }
            if self.changes.end().is_some_and(|end| end < t && wall >= end) {
                return Err(Ended);
            }
            core::hint::spin_loop();
        }
    }

    /// The levels at `t`, which must not be before the last change taken.
    fn level_at(&mut self, t: u32) -> Result<u8, Ended> {
        self.reach(t)?;
        let mut levels = self.taken;
        for i in 0..self.len {
            let c = self.held[(self.head + i) % BUFFER];
            if c.at > t {
                break;
            }
            levels = c.levels;
        }
        Ok(levels)
    }

    /// The levels at the source's clock.
    pub fn levels_now(&mut self) -> Result<u8, Ended> {
        self.level_at(self.now)
    }

    /// Forget every change up to the clock: a new screen reads the
    /// controls as they are, not what happened before it.
    pub fn skip_to_now(&mut self) -> Result<u8, Ended> {
        self.reach(self.now)?;
        self.split = 0;
        while self.front().is_some_and(|c| c.at <= self.now) {
            self.taken = self.pop().map_or(self.taken, |c| c.levels);
        }
        Ok(self.taken)
    }

    /// The levels after the last change taken: where a replay of the
    /// changes still held must start.
    pub fn taken(&self) -> u8 {
        self.taken
    }

    /// The changes held and not yet taken, oldest first.
    pub fn held(&self) -> impl Iterator<Item = Change> + '_ {
        (0..self.len).map(move |i| self.held[(self.head + i) % BUFFER])
    }

    /// Slots holding anything: changes still to come, or residue.
    pub fn residue(&self) -> usize {
        self.held
            .iter()
            .filter(|c| **c != Change::default())
            .count()
    }

    /// Zero every slot that holds no change still to come: after a PIN
    /// entry, nothing of its moves stays in memory.
    pub fn clear(&mut self) {
        for i in self.len..BUFFER {
            self.held[(self.head + i) % BUFFER] = Change::default();
        }
        self.split = 0;
        self.split_at = 0;
        self.split_levels = 0;
    }

    /// The next change at or before `until` (any change, if `None`), or
    /// `None` once the wall has passed `until` without one.
    fn next_change(&mut self, until: Option<u32>) -> Result<Option<Change>, Ended> {
        loop {
            let wall = self.changes.wall();
            self.pull();
            if let Some(c) = self.front() {
                if until.is_none_or(|u| c.at <= u) {
                    return Ok(self.pop());
                }
                return Ok(None);
            }
            match until {
                Some(u) if wall >= u => return Ok(None),
                _ => {}
            }
            if let Some(end) = self.changes.end() {
                if wall >= end && until.is_none_or(|u| u > end) {
                    return Err(Ended);
                }
            }
            core::hint::spin_loop();
        }
    }

    /// Feed `settle` from the changes, as they happen: at each change the
    /// previous levels at its millisecond and the new ones; with no change,
    /// the levels at the moment they would pass. Hands each reading passed
    /// on to `f` with its time, until `f` breaks.
    pub fn feed_settled<T>(
        &mut self,
        settle: &mut Settle,
        mut f: impl FnMut(u32, u8) -> ControlFlow<T>,
    ) -> Result<T, Ended> {
        self.split = 0;
        let start = self.now;
        let levels = self.level_at(start)?;
        let mut passed = false;
        if let Some(x) = settle.sample(levels, duration(start)) {
            passed = true;
            if let ControlFlow::Break(v) = f(start, x) {
                return Ok(v);
            }
        }
        loop {
            let ready = if passed {
                None
            } else {
                settle.passes_at().map(ms)
            };
            let (at, readings) = match self.next_change(ready)? {
                Some(c) => {
                    let previous = core::mem::replace(&mut self.taken, c.levels);
                    self.now = self.now.max(c.at);
                    (c.at, [Some(previous), Some(c.levels)])
                }
                None => {
                    let at = ready.unwrap_or(self.now);
                    self.now = self.now.max(at);
                    (at, [None, Some(self.taken)])
                }
            };
            for (i, levels) in readings.into_iter().enumerate() {
                let Some(levels) = levels else { continue };
                let r = settle.sample(levels, duration(at));
                if i == 1 {
                    // Offered at the moment it was to pass, a reading the
                    // rule still holds back waits for the next change.
                    passed = r.is_some() || readings[0].is_none();
                }
                if let Some(x) = r {
                    if let ControlFlow::Break(v) = f(at, x) {
                        return Ok(v);
                    }
                }
            }
        }
    }

    /// Feed `settle` by polling every `period`, as the Pi does.
    pub fn feed_polled<T>(
        &mut self,
        settle: &mut Settle,
        period: Duration,
        mut f: impl FnMut(u32, u8) -> ControlFlow<T>,
    ) -> Result<T, Ended> {
        self.split = 0;
        let mut t = self.now;
        loop {
            self.reach(t)?;
            while self.front().is_some_and(|c| c.at <= t) {
                self.taken = self.pop().map_or(self.taken, |c| c.levels);
            }
            self.now = self.now.max(t);
            if let Some(x) = settle.sample(self.taken, duration(t)) {
                if let ControlFlow::Break(v) = f(t, x) {
                    return Ok(v);
                }
            }
            t = t.saturating_add(ms(period));
        }
    }
}

impl<C: Changes> EdgeSource for Source<C> {
    type Error = Ended;

    fn now(&mut self) -> Result<Duration, Ended> {
        Ok(duration(self.now))
    }

    fn edge_within(&mut self, timeout: Duration) -> Result<Option<Edge>, Ended> {
        let deadline = self.now.saturating_add(ms(timeout));
        loop {
            if self.split != 0 {
                let line = self.split.trailing_zeros() as u8;
                self.split &= self.split - 1;
                return Ok(Some(Edge {
                    line,
                    down: self.split_levels >> line & 1 == 1,
                    at: duration(self.split_at),
                }));
            }
            let wall = self.changes.wall();
            self.pull();
            if let Some(c) = self.front() {
                if c.at <= deadline {
                    self.pop();
                    self.split = self.taken ^ c.levels;
                    self.split_at = c.at;
                    self.split_levels = c.levels;
                    self.taken = c.levels;
                    self.now = self.now.max(c.at);
                    continue;
                }
                self.now = deadline;
                return Ok(None);
            }
            if wall >= deadline {
                self.now = deadline;
                return Ok(None);
            }
            if self
                .changes
                .end()
                .is_some_and(|end| end < deadline && wall >= end)
            {
                return Err(Ended);
            }
            core::hint::spin_loop();
        }
    }

    fn released(&mut self) -> Result<bool, Ended> {
        Ok(self.levels_now()? & MAPPED == 0)
    }

    fn pressed(&mut self, line: u8) -> Result<bool, Ended> {
        Ok(self.levels_now()? >> line & 1 == 1)
    }
}

#[cfg(test)]
mod tests;
