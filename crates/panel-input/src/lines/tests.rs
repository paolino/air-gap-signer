use super::*;
use crate::press::{DEBOUNCE, DOWN, RIGHT, UP};
use std::vec::Vec;

/// Changes known in advance; the wall is the trace's end unless `step`
/// makes it advance by one millisecond per read, as a real sampler's would,
/// with each change offered only once the wall has reached it.
struct Known {
    changes: Vec<Change>,
    next: usize,
    wall: u32,
    step: bool,
    end: u32,
}

impl Known {
    fn new(changes: &[(u32, u8)], end: u32) -> Self {
        Self {
            changes: changes
                .iter()
                .map(|&(at, levels)| Change { at, levels })
                .collect(),
            next: 0,
            wall: end,
            step: false,
            end,
        }
    }

    fn stepping(mut self) -> Self {
        self.step = true;
        self.wall = 0;
        self
    }
}

impl Changes for Known {
    fn take(&mut self) -> Option<Change> {
        let c = *self.changes.get(self.next)?;
        if c.at > self.wall {
            return None;
        }
        self.next += 1;
        Some(c)
    }
    fn wall(&mut self) -> u32 {
        if self.step && self.wall < self.end {
            self.wall += 1;
        }
        self.wall
    }
    fn end(&self) -> Option<u32> {
        Some(self.end)
    }
    fn levels(&mut self) -> u8 {
        0
    }
    fn lost(&mut self) -> u32 {
        0
    }
}

fn ms(t: u64) -> Duration {
    Duration::from_millis(t)
}

const U: u8 = 1 << UP;
const R: u8 = 1 << RIGHT;

#[test]
fn edges_keep_their_milliseconds_and_the_clock_never_goes_back() {
    let mut s = Source::new(Known::new(&[(10, U), (15, 0)], 1000), 0, 0);
    s.advance(ms(100));
    let e = s.edge_within(DEBOUNCE).unwrap().unwrap();
    assert_eq!((e.line, e.down, e.at), (UP, true, ms(10)));
    assert_eq!(s.now().unwrap(), ms(100));
    let e = s.edge_within(DEBOUNCE).unwrap().unwrap();
    assert_eq!((e.line, e.down, e.at), (UP, false, ms(15)));
    assert_eq!(s.edge_within(DEBOUNCE).unwrap(), None);
    assert_eq!(s.now().unwrap(), ms(120));
}

#[test]
fn a_change_of_two_lines_is_one_edge_per_line_in_bit_order() {
    let mut s = Source::new(Known::new(&[(30, U | 1 << DOWN)], 1000), 0, 0);
    let a = s.edge_within(ms(50)).unwrap().unwrap();
    let b = s.edge_within(ms(50)).unwrap().unwrap();
    assert_eq!((a.line, a.at, b.line, b.at), (UP, ms(30), DOWN, ms(30)));
    assert_eq!(s.now().unwrap(), ms(30));
}

#[test]
fn levels_at_the_clock_include_changes_not_yet_taken_as_edges() {
    let mut s = Source::new(Known::new(&[(10, U), (70, 0)], 1000), 0, 0);
    s.advance(ms(50));
    assert!(s.pressed(UP).unwrap());
    assert!(!s.released().unwrap());
    s.advance(ms(50));
    assert!(s.released().unwrap());
}

#[test]
fn levels_wait_for_the_wall_to_pass_the_clock() {
    let mut s = Source::new(Known::new(&[(30, U)], 1000).stepping(), 0, 0);
    s.advance(ms(50));
    assert!(s.pressed(UP).unwrap());
}

#[test]
fn a_wait_past_the_end_of_a_trace_ends_it() {
    let mut s = Source::new(Known::new(&[(10, U)], 100), 0, 0);
    assert!(s.edge_within(ms(50)).unwrap().is_some());
    assert_eq!(s.edge_within(ms(200)), Err(Ended));
}

fn fed(changes: &[(u32, u8)], end: u32) -> Vec<(u32, u8)> {
    let mut s = Source::new(Known::new(changes, end), 0, 0);
    let mut settle = Settle::default();
    let mut out = Vec::new();
    let r: Result<(), Ended> = s.feed_settled(&mut settle, |at, c| {
        out.push((at, c));
        ControlFlow::Continue(())
    });
    assert_eq!(r, Err(Ended));
    out.dedup_by_key(|&mut (_, c)| c);
    out
}

#[test]
fn a_position_held_exactly_the_debounce_is_passed_on_at_its_end() {
    assert_eq!(
        fed(&[(200, U), (220, 0)], 400),
        [(20, 0), (220, U), (240, 0)]
    );
}

#[test]
fn a_position_held_less_is_not() {
    assert_eq!(fed(&[(200, U), (219, 0)], 400), [(20, 0)]);
}

#[test]
fn a_brief_chord_is_passed_on_at_once() {
    assert_eq!(
        fed(&[(200, U), (205, U | R), (207, U), (240, 0)], 400),
        [(20, 0), (205, U | R), (227, U), (260, 0)]
    );
}

#[test]
fn polling_every_ten_milliseconds_can_miss_a_short_position() {
    let mut s = Source::new(Known::new(&[(205, U), (227, 0)], 400), 0, 0);
    let mut settle = Settle::default();
    let mut out = Vec::new();
    let r: Result<(), Ended> = s.feed_polled(&mut settle, ms(10), |at, c| {
        out.push((at, c));
        ControlFlow::Continue(())
    });
    assert_eq!(r, Err(Ended));
    out.dedup_by_key(|&mut (_, c)| c);
    assert_eq!(out, [(20, 0)]);
    assert_eq!(
        fed(&[(205, U), (227, 0)], 400),
        [(20, 0), (225, U), (247, 0)]
    );
}

#[test]
fn a_wait_past_the_end_still_gets_the_changes_recorded_before_it() {
    let mut s = Source::new(Known::new(&[(90, U)], 100).stepping(), 0, 0);
    let e = s.edge_within(ms(500)).unwrap().unwrap();
    assert_eq!((e.line, e.at), (UP, ms(90)));
    assert!(s.pressed(UP).unwrap());
    assert_eq!(s.edge_within(ms(500)), Err(Ended));
}

#[test]
fn changes_taken_leave_nothing_behind() {
    let mut s = Source::new(Known::new(&[(10, U), (20, 0), (900, R)], 1000), 0, 0);
    s.advance(ms(30));
    assert!(s.pressed(UP).is_ok());
    assert_eq!(s.residue(), 3);
    s.skip_to_now().unwrap();
    s.clear();
    assert_eq!(s.residue(), 1);
}

#[test]
fn what_is_held_and_taken_is_where_a_replay_resumes() {
    let mut s = Source::new(Known::new(&[(10, U), (20, 0), (900, R)], 1000), 0, 0);
    s.advance(ms(30));
    assert!(s.pressed(UP).is_ok());
    assert_eq!(s.taken(), 0);
    let held: Vec<_> = s.held().map(|c| (c.at, c.levels)).collect();
    assert_eq!(held, [(10, U), (20, 0), (900, R)]);
    s.skip_to_now().unwrap();
    assert_eq!((s.taken(), s.held().count()), (0, 1));
}
