//! Replay, on the host, the changes the kit's demo recorded while a person
//! paged its review (`TRACE` lines), through the same loop, and compare the
//! events with the ones the board reported (`EVENT` lines): real switch
//! traces, recorded on the board, replayed to the same results.
//!
//!     cargo run -p panel-input --features replay --example replay_log -- <kit-demo log>
//!
//! Exits non-zero when the events differ, or when the log holds no review
//! text, no start or no event.
use panel_input::lines::{Change, Changes, Source};
use panel_input::replay::{levels_of, review_demo, Happened, NoPanel, Observer};
use review_model::state_bytes;

struct Recorded {
    changes: Vec<Change>,
    next: usize,
    end: u32,
}

impl Changes for Recorded {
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

struct Events(Vec<String>);

impl Observer for Events {
    fn happened(&mut self, at: u32, what: Happened) {
        match what {
            Happened::Button(e) => self.0.push(format!("{at} {e:?}")),
            Happened::Outcome(o) => self.0.push(format!("{at} {o:?}")),
            _ => {}
        }
    }
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("usage: replay_log <kit-demo log>");
    let log = std::fs::read_to_string(&path).expect("the log");
    let mut text: Option<Vec<&str>> = None;
    let mut start = None;
    let mut changes = Vec::new();
    let mut board = Vec::new();
    for line in log.lines() {
        // probe-rs prefixes each line with the host time ("12:31:27.688: ").
        let line = line.split_once(": ").map_or(line, |(t, rest)| {
            if t.chars()
                .all(|c| c.is_ascii_digit() || c == ':' || c == '.')
            {
                rest
            } else {
                line
            }
        });
        let mut words = line.splitn(3, ' ');
        match (words.next(), words.next(), words.next()) {
            (Some("REVIEW-TEXT"), _, _) => text.get_or_insert_with(Vec::new).push(
                line.strip_prefix("REVIEW-TEXT")
                    .unwrap_or("")
                    .strip_prefix(' ')
                    .unwrap_or(""),
            ),
            (Some("REVIEW-START"), Some(now), Some(levels)) => {
                let now = now.strip_prefix("now=").and_then(|n| n.parse().ok());
                let levels = levels.strip_prefix("levels=").and_then(levels_of);
                start = now.zip(levels);
            }
            (Some("TRACE"), Some(at), Some(letters)) => changes.push(Change {
                at: at.parse().expect("a millisecond"),
                levels: levels_of(letters.trim()).expect("levels"),
            }),
            (Some("EVENT"), Some(at), Some(what)) => board.push(format!("{at} {}", what.trim())),
            _ => {}
        }
    }
    let text = text.expect("no REVIEW-TEXT line").join("\n");
    let (now, levels) = start.expect("no REVIEW-START line");
    let end: u32 = board
        .last()
        .and_then(|e| e.split(' ').next()?.parse().ok())
        .expect("no EVENT line");
    let mut source = Source::new(
        Recorded {
            changes: changes.clone(),
            next: 0,
            end,
        },
        levels,
        now,
    );
    let mut bits = vec![0; state_bytes(text.len())];
    let mut host = Events(Vec::new());
    let _ = review_demo(
        &mut source,
        &text,
        review_display::COLS,
        review_display::ROWS,
        &mut bits,
        &mut NoPanel,
        &mut host,
    );
    println!(
        "{} changes recorded from {now} ms; board {} events, host {}",
        changes.len(),
        board.len(),
        host.0.len()
    );
    if host.0 == board {
        println!("SAME events, milliseconds included, last at {end} ms");
    } else {
        for (i, (b, h)) in board.iter().zip(&host.0).enumerate() {
            if b != h {
                println!("first difference at event {i}: board {b}, host {h}");
                break;
            }
        }
        println!("DIFFERENT");
        std::process::exit(1);
    }
}
