//! Switch traces replayed through the shared code, and the two loops the
//! kit's demo runs: the Pi demo's review loop and the Pi's practice trial.
//! The same functions run on the host, on the board with a trace given all
//! at once, and on the board in real time with the panel drawing.
//!
//! A trace is a list of level changes, one per line: the millisecond and
//! the controls down from then on (`U` up, `R` right, `D` down, `L` left,
//! `M` Mode, `C` Confirm, `.` none), then `end` and a final millisecond:
//!
//! ```text
//! trace review a-fresh-press
//! expect Confirm@170
//! 140 C
//! 198 .
//! end 1000
//! ```
use crate::lines::{Change, Changes, Ended, Source};
use crate::press::{wait_with_repeat, SETTLE};
use crate::settle::Settle;
use crate::{
    verify_practice_sequence, EntryEvent, PinEntry, Sequence, CONFIRM, DOWN, LEFT, MODE,
    PIN_COMPLETE_PAUSE, PIN_LENGTH, RIGHT, UP,
};
use core::fmt::{self, Write};
use core::ops::ControlFlow;
use review_model::{ButtonEvent, Outcome, Review, ReviewError, RowMarks, Screen, ScreenKind};

/// Changes a trace may hold.
pub const MAX_CHANGES: usize = 512;

/// The written traces, the same on the host and the board.
pub const TRACE_FILES: [&str; 3] = [
    include_str!("../traces/press.txt"),
    include_str!("../traces/review.txt"),
    include_str!("../traces/pin.txt"),
];

/// The Pi demo's sample review, which the review traces page.
pub const SAMPLE_REVIEW: &str = include_str!("../traces/sample-review.json");

/// Generated traces of each kind, seeds 1 to this.
pub const GENERATED: u64 = 16;

/// How long a generated trace runs, at most, in milliseconds.
const GENERATED_SPAN: u32 = 8_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Review,
    Pin,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Review => "review",
            Kind::Pin => "pin",
        }
    }
}

/// A trace: written in a file, or generated from a seed.
#[derive(Clone)]
pub struct Trace<'a> {
    pub kind: Kind,
    pub name: &'a str,
    pub seed: Option<u64>,
    /// The events the trace's file says it must give (`expect` line).
    pub expect: Option<&'a str>,
    pub changes: [Change; MAX_CHANGES],
    pub len: usize,
    pub end: u32,
}

impl Trace<'_> {
    fn empty(kind: Kind) -> Self {
        Trace {
            kind,
            name: "",
            seed: None,
            expect: None,
            changes: [Change::default(); MAX_CHANGES],
            len: 0,
            end: 0,
        }
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes[..self.len]
    }

    /// The trace's changes, offered all at once.
    pub fn replayed(&self) -> Replayed<'_> {
        Replayed {
            changes: self.changes(),
            next: 0,
            end: self.end,
        }
    }

    /// The levels at `at`.
    pub fn levels_at(&self, at: u32) -> u8 {
        self.changes()
            .iter()
            .take_while(|c| c.at <= at)
            .last()
            .map_or(0, |c| c.levels)
    }

    /// The shortest time any levels stood, from the first change on.
    pub fn shortest_position(&self) -> u32 {
        self.changes()
            .windows(2)
            .map(|w| w[1].at - w[0].at)
            .min()
            .unwrap_or(u32::MAX)
    }

    fn push(&mut self, at: u32, levels: u8) -> bool {
        let last = self.len.checked_sub(1).map(|i| self.changes[i]);
        match last {
            Some(c) if c.at > at => false,
            Some(c) if c.at == at => {
                self.changes[self.len - 1].levels = levels;
                true
            }
            Some(c) if c.levels == levels => true,
            None if levels == 0 => true,
            _ if self.len == MAX_CHANGES => false,
            _ => {
                self.changes[self.len] = Change { at, levels };
                self.len += 1;
                true
            }
        }
    }

    /// Write the trace's name as the transcript shows it.
    pub fn write_label(&self, out: &mut impl Write) -> fmt::Result {
        match self.seed {
            Some(seed) => write!(out, "generated-{}-{seed}", self.kind.name()),
            None => out.write_str(self.name),
        }
    }
}

/// A trace's changes, all known from the start: the wall is the trace's
/// end.
pub struct Replayed<'t> {
    changes: &'t [Change],
    next: usize,
    end: u32,
}

impl Changes for Replayed<'_> {
    fn take(&mut self) -> Option<Change> {
        let c = *self.changes.get(self.next)?;
        self.next += 1;
        Some(c)
    }
    fn wall(&mut self) -> u32 {
        self.end
    }
    fn end(&self) -> Option<u32> {
        Some(self.end)
    }
    fn levels(&mut self) -> u8 {
        self.changes.last().map_or(0, |c| c.levels)
    }
    fn lost(&mut self) -> u32 {
        0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
}

/// The letters of a level sample.
pub fn levels_of(letters: &str) -> Option<u8> {
    if letters == "." {
        return Some(0);
    }
    letters.chars().try_fold(0, |levels, c| {
        let bit = match c {
            'U' => UP,
            'R' => RIGHT,
            'D' => DOWN,
            'L' => LEFT,
            'M' => MODE,
            'C' => CONFIRM,
            _ => return None,
        };
        Some(levels | 1 << bit)
    })
}

/// The traces of a file, in order.
pub fn parse_traces(text: &str) -> Traces<'_> {
    Traces {
        lines: text.lines().enumerate(),
    }
}

pub struct Traces<'a> {
    lines: core::iter::Enumerate<core::str::Lines<'a>>,
}

impl<'a> Iterator for Traces<'a> {
    type Item = Result<Trace<'a>, ParseError>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut trace: Option<Trace<'a>> = None;
        for (n, line) in self.lines.by_ref() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let bad = Err(ParseError { line: n + 1 });
            let mut words = line.split_whitespace();
            let first = words.next().unwrap_or("");
            match (&mut trace, first) {
                (None, "trace") => {
                    let kind = match words.next() {
                        Some("review") => Kind::Review,
                        Some("pin") => Kind::Pin,
                        _ => return Some(bad),
                    };
                    let Some(name) = words.next() else {
                        return Some(bad);
                    };
                    let mut t = Trace::empty(kind);
                    t.name = name;
                    trace = Some(t);
                }
                (Some(t), "expect") => t.expect = Some(line["expect".len()..].trim()),
                (Some(t), "end") => {
                    let Some(end) = words.next().and_then(|w| w.parse().ok()) else {
                        return Some(bad);
                    };
                    if t.len > 0 && t.changes[t.len - 1].at > end {
                        return Some(bad);
                    }
                    t.end = end;
                    return trace.map(Ok);
                }
                (Some(t), at) => {
                    let at = at.parse().ok();
                    let levels = words.next().and_then(levels_of);
                    match (at, levels, words.next()) {
                        (Some(at), Some(levels), None) if t.push(at, levels) => {}
                        _ => return Some(bad),
                    }
                }
                (None, _) => return Some(bad),
            }
        }
        trace.map(|_| Err(ParseError { line: 0 }))
    }
}

/// A small seeded generator (xorshift64*), the same on every target.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// A number in `lo..=hi`.
    fn within(&mut self, lo: u32, hi: u32) -> u32 {
        lo + (self.next() % u64::from(hi - lo + 1)) as u32
    }
    fn chance(&mut self, percent: u32) -> bool {
        self.within(1, 100) <= percent
    }
}

/// A generated trace: presses of random length with random bounce, chords,
/// holds past the repeat delay, gaps near the debounce and near the
/// settling wait.
pub fn generate(kind: Kind, seed: u64) -> Trace<'static> {
    let mut r = Random::new(seed ^ if kind == Kind::Pin { 0x5049_4e00 } else { 0 });
    let mut t = Trace::empty(kind);
    t.seed = Some(seed);
    let mut at = 0u32;
    let controls: &[u8] = match kind {
        Kind::Review => &[
            UP, UP, DOWN, DOWN, DOWN, RIGHT, LEFT, MODE, CONFIRM, CONFIRM,
        ],
        Kind::Pin => &[UP, RIGHT, DOWN, LEFT, UP, RIGHT, DOWN, LEFT, MODE, CONFIRM],
    };
    while t.len + 24 < MAX_CHANGES && at < GENERATED_SPAN {
        at += match r.within(0, 9) {
            0..=1 => r.within(5, 40),
            2..=3 => r.within(90, 140),
            _ => r.within(150, 600),
        };
        let line = controls[r.within(0, controls.len() as u32 - 1) as usize];
        let hold = match r.within(0, 9) {
            0..=1 => r.within(5, 40),
            2..=7 => r.within(40, 300),
            _ => r.within(380, 900),
        };
        let mut levels = 1u8 << line;
        // Bounce on the press: the contact opens and closes again.
        for _ in 0..r.within(0, 3) {
            t.push(at, levels);
            at += r.within(1, 3);
            t.push(at, 0);
            at += r.within(1, 2);
        }
        t.push(at, levels);
        let start = at;
        if r.chance(10) {
            let other = controls[r.within(0, controls.len() as u32 - 1) as usize];
            at += r.within(1, 20);
            levels |= 1 << other;
            t.push(at, levels);
            at += r.within(1, 30);
            levels = 1 << line;
            t.push(at, levels);
        }
        at = at.max(start + hold);
        for _ in 0..r.within(0, 2) {
            t.push(at, 0);
            at += r.within(1, 3);
            t.push(at, levels);
            at += r.within(1, 2);
        }
        t.push(at, 0);
    }
    t.end = at + 1_500;
    t
}

/// Where the loops show what they show.
pub trait Panel {
    fn review(&mut self, review: &Review);
    fn message(&mut self, text: &str);
    fn pin_count(&mut self, accepted: usize, prompt: &str);
}

/// What the loops report, with its time on the source's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    Button(ButtonEvent),
    Outcome(Outcome),
    Progress(usize),
    Restart,
    Complete,
    Match,
}

pub trait Observer {
    fn happened(&mut self, at: u32, what: Happened);
}

/// Why a loop stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Ended,
    Review(ReviewError),
}

impl From<Ended> for Stop {
    fn from(_: Ended) -> Self {
        Stop::Ended
    }
}

fn settle_wait<C: Changes>(source: &mut Source<C>, by: core::time::Duration) {
    source.advance(by);
}

/// The Pi demo's loop (`signer-pi-demo`, `run`): the review's page, an
/// event, the review again; a message at the end, and any control starts
/// it again.
pub fn review_demo<C: Changes>(
    source: &mut Source<C>,
    text: &str,
    cols: usize,
    rows: usize,
    bits: &mut [u8],
    panel: &mut impl Panel,
    observer: &mut impl Observer,
) -> Result<core::convert::Infallible, Stop> {
    loop {
        bits.fill(0);
        let mut review = Review::new(text, cols, rows, bits).map_err(Stop::Review)?;
        let mut held = None;
        let outcome = loop {
            panel.review(&review);
            let event = wait_with_repeat(source, &mut held, settle_wait)?;
            observer.happened(source.now_ms(), Happened::Button(event));
            match review.handle(event) {
                Outcome::Continue => {}
                done => break done,
            }
        };
        observer.happened(source.now_ms(), Happened::Outcome(outcome));
        panel.message(match outcome {
            Outcome::Confirmed => "Confirmed. Any button to restart.",
            _ => "Rejected. Any button to restart.",
        });
        let event = wait_with_repeat(source, &mut None, settle_wait)?;
        observer.happened(source.now_ms(), Happened::Button(event));
    }
}

/// How the PIN's settling rule is fed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feed {
    /// At each change, as the board does.
    Changes,
    /// Every 10 ms, as the Pi does.
    Polled,
}

/// The Pi's practice trial (`--panel-trial`): nine moves to set, the same
/// nine to repeat until they match. Only the count is shown or reported.
pub fn practice_trial<C: Changes>(
    source: &mut Source<C>,
    feed: Feed,
    panel: &mut impl Panel,
    observer: &mut impl Observer,
) -> Result<(), Ended> {
    verify_practice_sequence(|prompt| enter(source, feed, panel, observer, prompt))?;
    observer.happened(source.now_ms(), Happened::Match);
    Ok(())
}

fn enter<C: Changes>(
    source: &mut Source<C>,
    feed: Feed,
    panel: &mut impl Panel,
    observer: &mut impl Observer,
    prompt: &str,
) -> Result<Sequence, Ended> {
    loop {
        panel.pin_count(0, prompt);
        source.advance(SETTLE);
        source.skip_to_now()?;
        let mut entry = PinEntry::default();
        let mut settle = Settle::default();
        let step = |at: u32, contacts: u8| match entry.sample(contacts) {
            EntryEvent::Pending => ControlFlow::Continue(()),
            EntryEvent::Progress(count) => {
                observer.happened(at, Happened::Progress(count));
                panel.pin_count(count, prompt);
                ControlFlow::Continue(())
            }
            EntryEvent::Restart => {
                observer.happened(at, Happened::Restart);
                ControlFlow::Break(None)
            }
            EntryEvent::Complete(sequence) => {
                observer.happened(at, Happened::Complete);
                panel.pin_count(PIN_LENGTH, prompt);
                ControlFlow::Break(Some(sequence))
            }
        };
        let done = match feed {
            Feed::Changes => source.feed_settled(&mut settle, step),
            Feed::Polled => source.feed_polled(&mut settle, crate::press::POLL, step),
        };
        let done = match done {
            Ok(done) => done,
            Err(Ended) => {
                source.clear();
                return Err(Ended);
            }
        };
        source.clear();
        if let Some(sequence) = done {
            source.advance(PIN_COMPLETE_PAUSE);
            return Ok(sequence);
        }
    }
}

/// FNV-1a, 64 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Digest(pub u64);

impl Default for Digest {
    fn default() -> Self {
        Digest(0xcbf2_9ce4_8422_2325)
    }
}

impl Digest {
    pub fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

impl Screen for Digest {
    fn begin(&mut self, kind: ScreenKind) {
        self.bytes(&[0xf0, kind as u8]);
    }
    fn begin_row(&mut self, marks: RowMarks) {
        let m = u8::from(marks.header)
            | u8::from(marks.selected) << 1
            | u8::from(marks.pending) << 2
            | u8::from(marks.waived) << 3;
        self.bytes(&[0xf1, m]);
    }
    fn text(&mut self, piece: &str) {
        self.bytes(piece.as_bytes());
    }
    fn end_row(&mut self) {
        self.bytes(&[0xf2]);
    }
}

impl Write for Digest {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.bytes(s.as_bytes());
        Ok(())
    }
}

/// A panel that digests every screen it is given and passes it on.
pub struct Recorder<'p, P> {
    pub inner: &'p mut P,
    pub digest: Digest,
    pub screens: u32,
}

impl<'p, P: Panel> Recorder<'p, P> {
    pub fn new(inner: &'p mut P) -> Self {
        Recorder {
            inner,
            digest: Digest::default(),
            screens: 0,
        }
    }
}

impl<P: Panel> Panel for Recorder<'_, P> {
    fn review(&mut self, review: &Review) {
        self.screens += 1;
        review.view(&mut self.digest);
        self.inner.review(review);
    }
    fn message(&mut self, text: &str) {
        self.screens += 1;
        self.digest.bytes(&[0xf3]);
        self.digest.bytes(text.as_bytes());
        self.inner.message(text);
    }
    fn pin_count(&mut self, accepted: usize, prompt: &str) {
        self.screens += 1;
        self.digest.bytes(&[0xf4]);
        let _ = crate::write_pin_count(&mut self.digest, accepted, prompt);
        self.inner.pin_count(accepted, prompt);
    }
}

/// A panel that shows nothing.
pub struct NoPanel;

impl Panel for NoPanel {
    fn review(&mut self, _: &Review) {}
    fn message(&mut self, _: &str) {}
    fn pin_count(&mut self, _: usize, _: &str) {}
}

/// Writes each event as `name@ms`, separated by commas.
struct Events<'w, W> {
    out: &'w mut W,
    first: bool,
    outcome: &'static str,
    failed: bool,
}

impl<W: Write> Observer for Events<'_, W> {
    fn happened(&mut self, at: u32, what: Happened) {
        let sep = if core::mem::take(&mut self.first) {
            ""
        } else {
            ","
        };
        let r = match what {
            Happened::Button(e) => write!(self.out, "{sep}{e:?}@{at}"),
            Happened::Outcome(o) => {
                self.outcome = match o {
                    Outcome::Confirmed => "confirmed",
                    Outcome::Rejected => "rejected",
                    Outcome::Continue => "continue",
                };
                write!(self.out, "{sep}{}@{at}", self.outcome)
            }
            Happened::Progress(n) => write!(self.out, "{sep}progress{n}@{at}"),
            Happened::Restart => write!(self.out, "{sep}restart@{at}"),
            Happened::Complete => write!(self.out, "{sep}complete@{at}"),
            Happened::Match => {
                self.outcome = "match";
                write!(self.out, "{sep}match@{at}")
            }
        };
        self.failed |= r.is_err();
    }
}

/// What a replay needs besides the trace.
pub struct Setting<'a> {
    pub review: &'a str,
    pub cols: usize,
    pub rows: usize,
    pub feed: Feed,
}

/// An observer that notes nothing.
pub struct Quiet;

impl Observer for Quiet {
    fn happened(&mut self, _: u32, _: Happened) {}
}

/// Two observers told the same things, in order.
struct Both<'a, A, B>(&'a mut A, &'a mut B);

impl<A: Observer, B: Observer> Observer for Both<'_, A, B> {
    fn happened(&mut self, at: u32, what: Happened) {
        self.0.happened(at, what);
        self.1.happened(at, what);
    }
}

/// Every trace, in the order both transcripts list them: the written ones
/// file by file, then the generated review traces and the generated PIN
/// traces, seeds 1 to [`GENERATED`].
pub fn each_trace(mut f: impl FnMut(&Trace)) -> Result<(), ParseError> {
    for file in TRACE_FILES {
        for trace in parse_traces(file) {
            f(&trace?);
        }
    }
    for kind in [Kind::Review, Kind::Pin] {
        for seed in 1..=GENERATED {
            f(&generate(kind, seed));
        }
    }
    Ok(())
}

/// Replay one trace through `source` and write its transcript line:
/// `REPLAY <kind> <name> events=<e@ms,…> outcome=<o> screens=<n> digest=<hex>`.
/// `extra` is told every event too (the board times them).
pub fn replay<C: Changes, W: Write>(
    trace: &Trace,
    source: &mut Source<C>,
    setting: &Setting,
    bits: &mut [u8],
    panel: &mut impl Panel,
    extra: &mut impl Observer,
    out: &mut W,
) -> fmt::Result {
    write!(out, "REPLAY {} ", trace.kind.name())?;
    trace.write_label(out)?;
    out.write_str(" events=")?;
    let mut recorder = Recorder::new(panel);
    let mut events = Events {
        out,
        first: true,
        outcome: "continue",
        failed: false,
    };
    let mut both = Both(&mut events, extra);
    let stop = match trace.kind {
        Kind::Review => match review_demo(
            source,
            setting.review,
            setting.cols,
            setting.rows,
            bits,
            &mut recorder,
            &mut both,
        ) {
            Err(Stop::Review(_)) => "refused",
            Err(Stop::Ended) => both.0.outcome,
            Ok(never) => match never {},
        },
        Kind::Pin => match practice_trial(source, setting.feed, &mut recorder, &mut both) {
            Ok(()) => "match",
            Err(Ended) => "unfinished",
        },
    };
    if events.failed {
        return Err(fmt::Error);
    }
    writeln!(
        events.out,
        " outcome={stop} screens={} digest={:016x}",
        recorder.screens, recorder.digest.0
    )
}
