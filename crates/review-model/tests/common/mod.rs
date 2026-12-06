//! Shared by the review model's tests: screens as comparable values, the
//! decoder corpora, and an observer that drives the oracle alongside.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use review_model::walk::{Observer, Scenario, Step};
use review_model::{Outcome, Review, RowMarks, Screen, ScreenKind, UnreadPage};

use crate::oracle;

/// One screen, as text and marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    pub kind: ScreenKind,
    pub header: String,
    pub rows: Vec<(String, Marks)>,
}

/// A row's marks, without the header flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marks {
    pub selected: bool,
    pub pending: bool,
    pub waived: bool,
}

/// A [`Screen`] that records what it is given, and checks the calls come
/// in the order the trait states.
#[derive(Default)]
pub struct Recorder {
    kind: Option<ScreenKind>,
    header: Option<String>,
    rows: Vec<(String, Marks)>,
    row: Option<(String, RowMarks)>,
}

impl Screen for Recorder {
    fn begin(&mut self, kind: ScreenKind) {
        assert!(self.kind.is_none(), "begin twice");
        self.kind = Some(kind);
    }
    fn begin_row(&mut self, marks: RowMarks) {
        assert!(self.kind.is_some(), "a row before begin");
        assert!(self.row.is_none(), "a row inside a row");
        assert_eq!(
            marks.header,
            self.header.is_none(),
            "the header comes first, once"
        );
        self.row = Some((String::new(), marks));
    }
    fn text(&mut self, piece: &str) {
        self.row
            .as_mut()
            .expect("text outside a row")
            .0
            .push_str(piece);
    }
    fn end_row(&mut self) {
        let (text, marks) = self.row.take().expect("end_row outside a row");
        if marks.header {
            self.header = Some(text);
        } else {
            self.rows.push((
                text,
                Marks {
                    selected: marks.selected,
                    pending: marks.pending,
                    waived: marks.waived,
                },
            ));
        }
    }
}

impl Recorder {
    pub fn shot(self) -> Shot {
        assert!(self.row.is_none(), "an unfinished row");
        Shot {
            kind: self.kind.expect("no screen"),
            header: self.header.expect("no header"),
            rows: self.rows,
        }
    }
}

pub fn shot(review: &Review) -> Shot {
    let mut r = Recorder::default();
    review.view(&mut r);
    r.shot()
}

pub fn unread_shot(review: &Review, page: &UnreadPage) -> Shot {
    let mut r = Recorder::default();
    review.unread_view(page, &mut r);
    r.shot()
}

pub fn oracle_shot(view: oracle::review::View) -> Shot {
    match view {
        oracle::review::View::Overview { header, rows } => Shot {
            kind: ScreenKind::Overview,
            header,
            rows: rows
                .into_iter()
                .map(|r| {
                    (
                        r.text,
                        Marks {
                            selected: r.selected,
                            pending: r.pending,
                            waived: r.waived,
                        },
                    )
                })
                .collect(),
        },
        oracle::review::View::Detail { header, rows } => Shot {
            kind: ScreenKind::Detail,
            header,
            rows: rows.into_iter().map(|r| (r, Marks::default())).collect(),
        },
    }
}

/// The oracle's review of `text`, as the Pi built it.
pub fn oracle_review(
    text: &str,
    cols: usize,
    rows: usize,
) -> Result<oracle::review::Review, oracle::review::ReviewError> {
    let value: serde_json::Value = serde_json::from_str(text).expect("the oracle parses the text");
    oracle::review::Review::new(oracle::display::json_to_lines(&value), cols, rows)
}

/// The grids compared: the Pi (240 × 240 at the 18-pixel font, and the
/// kit at the same font: `FbDisplay` fits 21 columns), 22 × 11 (which the
/// board's walks ran at first), the kit with an 8 × 16 font, the smallest
/// accepted, the simulator.
pub const GRIDS: [(usize, usize); 5] = [(21, 11), (22, 11), (30, 15), (16, 4), (80, 48)];

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every decoder corpus input, as `(name, bytes)`.
pub fn corpus() -> Vec<(String, Vec<u8>)> {
    let mut inputs = Vec::new();
    for dir in [
        "firmware/stm32-decoder/inputs",
        "hardware/stm32-measurements/decoder-footprint/inputs",
        "interpreters/cardano-tx/tests/mainnet",
        "interpreters/cardano-tx/tests/fixtures",
    ] {
        let mut files: Vec<_> = std::fs::read_dir(repo().join(dir))
            .unwrap_or_else(|e| panic!("{dir}: {e}"))
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "cbor"))
            .collect();
        files.sort();
        assert!(!files.is_empty(), "{dir} holds no inputs");
        for path in files {
            let name = format!("{dir}/{}", path.file_name().unwrap().to_string_lossy());
            inputs.push((name, std::fs::read(&path).unwrap()));
        }
    }
    inputs
}

/// The review texts of the corpus: `describe` for every input, and the
/// Conway preview as the Pi's native path shows it for the fixtures.
/// Refused inputs are counted, not returned.
pub fn corpus_reviews() -> (Vec<(String, String)>, usize) {
    let mut reviews = Vec::new();
    let mut refused = 0;
    for (name, bytes) in corpus() {
        match cardano_tx::describe(&bytes) {
            Ok(text) => reviews.push((name.clone(), text)),
            Err(_) => refused += 1,
        }
        if name.contains("/fixtures/") {
            if let Ok((fields, _, _)) = cardano_tx::conway_preview(&bytes) {
                reviews.push((
                    format!("{name} (preview)"),
                    serde_json::to_string(&fields).unwrap(),
                ));
            }
        }
    }
    (reviews, refused)
}

/// Drives the oracle through the same steps as the walk and compares
/// every screen, outcome and count.
pub struct Compare<'a> {
    pub name: &'a str,
    pub text: &'a str,
    pub cols: usize,
    pub rows: usize,
    pub oracle: Option<oracle::review::Review>,
    pub unread: Option<oracle::review::UnreadPage>,
    pub scenario: Option<Scenario>,
    pub steps: u64,
}

impl<'a> Compare<'a> {
    pub fn new(name: &'a str, text: &'a str, cols: usize, rows: usize) -> Self {
        Self {
            name,
            text,
            cols,
            rows,
            oracle: None,
            unread: None,
            scenario: None,
            steps: 0,
        }
    }

    fn fail(
        &self,
        step: Step,
        what: &str,
        new: &dyn std::fmt::Debug,
        old: &dyn std::fmt::Debug,
    ) -> ! {
        panic!(
            "{} at {}x{}, {:?}, step {} ({step:?}): {what} differs\n new: {new:#?}\n old: {old:#?}",
            self.name, self.cols, self.rows, self.scenario, self.steps
        )
    }
}

impl Observer for Compare<'_> {
    fn start(&mut self, scenario: Scenario) {
        self.scenario = Some(scenario);
        self.unread = None;
        self.oracle = Some(
            oracle_review(self.text, self.cols, self.rows)
                .unwrap_or_else(|e| panic!("{}: the oracle refuses: {e}", self.name)),
        );
    }

    fn after(
        &mut self,
        review: &Review,
        step: Step,
        outcome: Outcome,
        unread: Option<&UnreadPage>,
    ) {
        self.steps += 1;
        let oracle = self.oracle.as_mut().expect("a step before start");
        let old_outcome = match step {
            Step::Start => oracle::review::Outcome::Continue,
            Step::Press(event) => oracle.handle(oracle_event(event)),
            Step::FirstUnread => {
                self.unread = oracle.first_unread();
                oracle::review::Outcome::Continue
            }
            Step::AdvanceUnread => {
                let page = self.unread.take().expect("advance without a page");
                self.unread = oracle.advance_unread(page);
                oracle::review::Outcome::Continue
            }
        };
        let old_outcome = match old_outcome {
            oracle::review::Outcome::Continue => Outcome::Continue,
            oracle::review::Outcome::Confirmed => Outcome::Confirmed,
            oracle::review::Outcome::Rejected => Outcome::Rejected,
        };
        if outcome != old_outcome {
            self.fail(step, "outcome", &outcome, &old_outcome);
        }
        let oracle = self.oracle.as_ref().unwrap();
        if review.remaining() != oracle.remaining() {
            self.fail(step, "remaining", &review.remaining(), &oracle.remaining());
        }
        let (new, old) = match (unread, &self.unread) {
            (Some(page), Some(old_page)) => (
                unread_shot(review, page),
                oracle_shot(oracle.unread_view(old_page)),
            ),
            (None, None) => (shot(review), oracle_shot(oracle.view())),
            (new, old) => self.fail(step, "guided reading", &new.is_some(), &old.is_some()),
        };
        if new != old {
            self.fail(step, "screen", &new, &old);
        }
    }
}

pub fn oracle_event(event: review_model::ButtonEvent) -> oracle::review::ButtonEvent {
    use oracle::review::ButtonEvent as O;
    use review_model::ButtonEvent as N;
    match event {
        N::Confirm => O::Confirm,
        N::Reject => O::Reject,
        N::Up => O::Up,
        N::Down => O::Down,
        N::UpHeld => O::UpHeld,
        N::DownHeld => O::DownHeld,
        N::Open => O::Open,
        N::Back => O::Back,
        N::Mode => O::Mode,
    }
}

/// Run every scenario on `text` at `cols` x `rows`, comparing with the
/// oracle; the steps compared, and whether the random walk stopped at a
/// nested undo.
pub fn compare(name: &str, text: &str, cols: usize, rows: usize) -> (u64, bool) {
    let mut bits = vec![0u8; review_model::state_bytes(text.len())];
    let mut compare = Compare::new(name, text, cols, rows);
    let tally = review_model::walk::every_scenario(
        text,
        cols,
        rows,
        &mut bits,
        seed(name),
        review_model::walk::Limits {
            random_events: 1_000,
            guided_pages: u32::MAX,
        },
        &mut compare,
    )
    .unwrap_or_else(|e| panic!("{name} at {cols}x{rows}: refused: {e}"));
    assert_eq!(
        tally.steps, compare.steps,
        "{name}: every step was observed"
    );
    assert!(tally.steps > 0, "{name}: the walk did nothing");
    (tally.steps, tally.random_stopped)
}

/// [`compare`] every `(name, text)` at every grid, spread over the cores;
/// the steps compared, and the random walks stopped at a nested undo.
pub fn compare_all(texts: &[(String, String)]) -> (u64, u32) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let work: Vec<_> = texts
        .iter()
        .flat_map(|(n, t)| GRIDS.iter().map(move |&(c, r)| (n, t, c, r)))
        .collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let (mut steps, mut stopped) = (0, 0);
                    while let Some(&(name, text, cols, rows)) =
                        work.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let (s, k) = compare(name, text, cols, rows);
                        steps += s;
                        stopped += u32::from(k);
                    }
                    (steps, stopped)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("a comparison failed"))
            .fold((0, 0), |(a, b), (c, d)| (a + c, b + d))
    })
}

/// A seed fixed per input.
pub fn seed(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}
