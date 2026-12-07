//! Switch traces through the shared code, on the host: the written traces
//! give the events their files expect; the Pi's polling agrees with the
//! board's feed where it can; a PIN leaves no trace of its moves in what is
//! shown or reported.
use panel_input::lines::{Change, Changes, Source};
use panel_input::replay::{
    generate, parse_traces, replay, Feed, Kind, Panel, Quiet, Setting, Trace, GENERATED,
    SAMPLE_REVIEW, TRACE_FILES,
};
use review_model::{state_bytes, Review};
use std::cell::Cell;
use std::rc::Rc;

fn setting(feed: Feed) -> Setting<'static> {
    Setting {
        review: SAMPLE_REVIEW,
        cols: review_display::COLS,
        rows: review_display::ROWS,
        feed,
    }
}

fn written() -> Vec<Trace<'static>> {
    TRACE_FILES
        .iter()
        .flat_map(|file| parse_traces(file))
        .map(|t| t.expect("every trace file parses"))
        .collect()
}

fn line_with<C: Changes>(trace: &Trace, changes: C, feed: Feed, panel: &mut impl Panel) -> String {
    let mut source = Source::new(changes, 0, 0);
    let mut bits = vec![0; state_bytes(SAMPLE_REVIEW.len())];
    let mut out = String::new();
    replay(
        trace,
        &mut source,
        &setting(feed),
        &mut bits,
        panel,
        &mut Quiet,
        &mut out,
    )
    .unwrap();
    out
}

fn line(trace: &Trace, feed: Feed) -> String {
    line_with(
        trace,
        trace.replayed(),
        feed,
        &mut panel_input::replay::NoPanel,
    )
}

fn field<'l>(line: &'l str, name: &str) -> &'l str {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix(name).and_then(|w| w.strip_prefix('=')))
        .unwrap_or_else(|| panic!("no {name} in {line}"))
}

#[test]
fn every_written_trace_gives_the_events_it_expects() {
    let traces = written();
    let expecting: Vec<_> = traces.iter().filter(|t| t.expect.is_some()).collect();
    assert!(
        expecting.len() >= 20,
        "only {} traces expect events",
        expecting.len()
    );
    let mut wrong = Vec::new();
    for t in expecting {
        let l = line(t, Feed::Changes);
        if field(&l, "events") != t.expect.unwrap() {
            wrong.push(format!(
                "{}: expected {}\n  got {l}",
                t.name,
                t.expect.unwrap()
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn trace_names_are_unique_and_kinds_are_both_present() {
    let traces = written();
    let mut names: Vec<_> = traces.iter().map(|t| t.name).collect();
    names.sort();
    let n = names.len();
    names.dedup();
    assert_eq!(names.len(), n, "a trace name is used twice");
    assert!(traces.iter().any(|t| t.kind == Kind::Review));
    assert!(traces.iter().any(|t| t.kind == Kind::Pin));
}

#[test]
fn a_bad_trace_is_refused_with_its_line() {
    for (text, line) in [
        ("trace review x\n10 Q\nend 20\n", 2),
        ("trace review x\n30 U\n20 .\nend 40\n", 3),
        ("trace review x\n30 U\nend 20\n", 3),
        ("10 U\n", 1),
        ("trace sideways x\nend 1\n", 1),
    ] {
        let first = parse_traces(text).next().unwrap();
        assert_eq!(first.err().map(|e| e.line), Some(line), "{text:?}");
    }
}

#[test]
fn generated_traces_are_reproducible_and_reach_repeats_chords_and_whole_entries() {
    let mut repeats = 0;
    let mut chords = 0;
    let mut completes = 0;
    for kind in [Kind::Review, Kind::Pin] {
        for seed in 1..=GENERATED {
            let a = generate(kind, seed);
            let b = generate(kind, seed);
            assert_eq!(a.changes(), b.changes());
            assert!(a.len > 10, "seed {seed} made {} changes", a.len);
            chords += a
                .changes()
                .iter()
                .filter(|c| c.levels.count_ones() > 1)
                .count();
            let l = line(&a, Feed::Changes);
            repeats += l.matches("Held@").count();
            completes += l.matches("complete@").count();
        }
    }
    assert!(
        repeats > 0 && chords > 0 && completes > 0,
        "{repeats} {chords} {completes}"
    );
}

fn without_times(events: &str) -> Vec<&str> {
    events
        .split(',')
        .filter(|e| !e.is_empty())
        .map(|e| e.split('@').next().unwrap())
        .collect()
}

#[test]
fn the_pis_polling_gives_the_same_pin_moves_where_every_position_stands_31_ms() {
    let generated: Vec<_> = (1..=GENERATED).map(|s| generate(Kind::Pin, s)).collect();
    let traces = written();
    let mut compared = 0;
    let mut moves = 0;
    for t in traces
        .iter()
        .chain(&generated)
        .filter(|t| t.kind == Kind::Pin)
    {
        if t.shortest_position() < 31 {
            continue;
        }
        let fed = line(t, Feed::Changes);
        let polled = line(t, Feed::Polled);
        assert_eq!(
            without_times(field(&fed, "events")),
            without_times(field(&polled, "events")),
            "{}",
            t.name
        );
        assert_eq!(field(&fed, "outcome"), field(&polled, "outcome"));
        compared += 1;
        moves += fed.matches("progress").count();
    }
    assert!(
        compared >= 5 && moves >= 20,
        "{compared} traces compared, {moves} moves"
    );
}

/// Changes that also tell a shared cell the last levels: what a careless
/// panel or log could leak.
struct Telling<'t> {
    inner: panel_input::replay::Replayed<'t>,
    last: Rc<Cell<u8>>,
}

impl Changes for Telling<'_> {
    fn take(&mut self) -> Option<Change> {
        let c = self.inner.take()?;
        if c.levels != 0 {
            self.last.set(c.levels);
        }
        Some(c)
    }
    fn wall(&mut self) -> u32 {
        self.inner.wall()
    }
    fn end(&self) -> Option<u32> {
        self.inner.end()
    }
    fn levels(&mut self) -> u8 {
        self.inner.levels()
    }
    fn lost(&mut self) -> u32 {
        self.inner.lost()
    }
}

/// A panel that keeps the text of everything it draws; with `leak`, it
/// also appends the last move's levels to each count, the careless screen
/// the secrecy check must catch.
struct Drawn {
    text: String,
    leak: Option<Rc<Cell<u8>>>,
}

impl Panel for Drawn {
    fn review(&mut self, r: &Review) {
        let mut d = panel_input::replay::Digest::default();
        r.view(&mut d);
        self.text.push_str(&format!("[review {:016x}]", d.0));
    }
    fn message(&mut self, t: &str) {
        self.text.push_str(&format!("[{t}]"));
    }
    fn pin_count(&mut self, accepted: usize, prompt: &str) {
        self.text.push('[');
        panel_input::write_pin_count(&mut self.text, accepted, prompt).unwrap();
        if let Some(last) = &self.leak {
            self.text.push_str(&format!(" {}", last.get()));
        }
        self.text.push(']');
    }
}

fn secrecy_pair() -> (Trace<'static>, Trace<'static>) {
    let traces = written();
    let find = |n: &str| traces.iter().find(|t| t.name == n).unwrap().clone();
    (find("secrecy-a"), find("secrecy-b"))
}

/// The transcript without the trace's name, and everything drawn.
fn observed(t: &Trace, leak: bool) -> String {
    let last = Rc::new(Cell::new(0));
    let changes = Telling {
        inner: t.replayed(),
        last: last.clone(),
    };
    let mut drawn = Drawn {
        text: String::new(),
        leak: leak.then_some(last),
    };
    let l = line_with(t, changes, Feed::Changes, &mut drawn);
    let mut words: Vec<_> = l.split_whitespace().collect();
    words.remove(2);
    format!("{} {}", words.join(" "), drawn.text)
}

#[test]
fn different_pins_with_the_same_timing_give_the_same_screens_and_report() {
    let (a, b) = secrecy_pair();
    assert_ne!(a.changes(), b.changes());
    assert!(observed(&a, false).contains("outcome=match"));
    assert!(observed(&a, false).contains("[9/9 moves."));
    assert_eq!(observed(&a, false), observed(&b, false));
}

#[test]
fn the_secrecy_check_sees_a_screen_that_shows_the_last_move() {
    let (a, b) = secrecy_pair();
    assert_ne!(observed(&a, true), observed(&b, true));
}

#[test]
fn the_secrecy_check_sees_a_log_of_the_changes() {
    let (a, b) = secrecy_pair();
    let logged = |t: &Trace| {
        let mut out = observed(t, false);
        for c in t.changes() {
            out.push_str(&format!(" TRACE {} {}", c.at, c.levels));
        }
        out
    };
    assert_ne!(logged(&a), logged(&b));
}
