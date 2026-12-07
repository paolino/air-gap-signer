//! The Pi's press tests (`signer-pi/src/buttons/tests.rs` before the move),
//! with the lines named by their `panel-input` bit.
use super::*;
use std::collections::VecDeque;
use std::vec::Vec;

type Transition = (u64, u8, bool);

/// The first time is when the contact moved; delivery may lag behind.
/// Level reads always reflect the physical timeline, even during a wait.
struct Rig {
    time: Duration,
    physical: Vec<Transition>,
    queue: VecDeque<(Duration, Edge)>,
}

fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

impl Rig {
    fn new(events: &[Transition]) -> Self {
        let queue = events
            .iter()
            .map(|&(t, line, down)| {
                (
                    ms(t),
                    Edge {
                        at: ms(t),
                        line,
                        down,
                    },
                )
            })
            .collect();
        Self {
            time: Duration::ZERO,
            physical: events.to_vec(),
            queue,
        }
    }

    fn press(&mut self, held: &mut Option<Held>) -> ButtonEvent {
        wait_with_repeat(self, held, |rig, d| rig.time += d).unwrap()
    }

    fn level(&self, line: u8) -> bool {
        self.physical
            .iter()
            .rev()
            .find(|&&(t, l, _)| ms(t) <= self.time && l == line)
            .is_some_and(|&(_, _, down)| down)
    }
}

impl EdgeSource for Rig {
    type Error = core::convert::Infallible;

    fn now(&mut self) -> Result<Duration, Self::Error> {
        Ok(self.time)
    }

    fn edge_within(&mut self, wait: Duration) -> Result<Option<Edge>, Self::Error> {
        assert!(self.time < ms(5000), "timed out waiting for a fresh press");
        let until = self.time + wait;
        if self
            .queue
            .front()
            .is_some_and(|(delivery, _)| *delivery <= until)
        {
            let (delivery, edge) = self.queue.pop_front().unwrap();
            self.time = self.time.max(delivery);
            return Ok(Some(edge));
        }
        self.time = until;
        Ok(None)
    }

    fn pressed(&mut self, line: u8) -> Result<bool, Self::Error> {
        Ok(self.level(line))
    }

    fn released(&mut self) -> Result<bool, Self::Error> {
        Ok(LINES.iter().all(|&l| !self.level(l)))
    }
}

#[test]
fn only_the_six_review_controls_are_mapped() {
    use ButtonEvent::*;
    assert_eq!(
        LINES.map(event_for),
        [Up, Open, Down, Back, Mode, Confirm].map(Some)
    );
    assert_eq!(event_for(CENTRE), None);
    assert_eq!(event_for(7), None);
}

#[test]
fn a_press_started_before_arming_and_delivered_late_cannot_confirm() {
    // Confirm starts and ends before arming at 120 ms. A short bounce after
    // arming would look like a new Confirm without the original timestamp.
    let mut rig = Rig::new(&[
        (114, CONFIRM, true),
        (118, CONFIRM, false),
        (125, CONFIRM, true),
        (160, CONFIRM, false),
        (220, MODE, true),
    ]);
    rig.queue[0].0 = ms(123);
    rig.queue[1].0 = ms(124);
    assert_eq!(rig.press(&mut None), ButtonEvent::Mode);
}

#[test]
fn queued_presses_and_controls_held_across_the_screen_are_discarded() {
    for start in [0, 50, 115, 120] {
        let mut rig = Rig::new(&[
            (start, CONFIRM, true),
            (180, CONFIRM, false),
            (220, RIGHT, true),
        ]);
        assert_eq!(rig.press(&mut None), ButtonEvent::Open);
    }
}

#[test]
fn a_fresh_bouncing_press_is_accepted_once_after_settling() {
    let mut rig = Rig::new(&[
        (140, CONFIRM, true),
        (144, CONFIRM, false),
        (150, CONFIRM, true),
        (198, CONFIRM, false),
        (350, MODE, true),
    ]);
    let mut held = None;
    assert_eq!(rig.press(&mut held), ButtonEvent::Confirm);
    assert_eq!(rig.time, ms(170));
    assert_eq!(rig.press(&mut held), ButtonEvent::Mode);
}

#[test]
fn brief_pulses_and_overlapping_presses_do_not_confirm() {
    let mut rig = Rig::new(&[
        (140, CONFIRM, true),
        (144, CONFIRM, false),
        (180, CONFIRM, true),
        (185, RIGHT, true),
        (215, CONFIRM, false),
        (220, RIGHT, false),
        (250, MODE, true),
    ]);
    assert_eq!(rig.press(&mut None), ButtonEvent::Mode);
}

#[test]
fn only_held_up_and_down_repeat_and_stop_on_release() {
    use ButtonEvent::*;
    for (line, tap, repeat) in [(DOWN, Down, DownHeld), (UP, Up, UpHeld)] {
        let mut rig = Rig::new(&[(140, line, true), (705, line, false), (900, MODE, true)]);
        let mut held = None;
        assert_eq!(rig.press(&mut held), tap);
        let pressed = rig.time;
        assert_eq!(rig.press(&mut held), repeat);
        assert_eq!(rig.time - pressed, REPEAT_DELAY);
        assert_eq!(rig.press(&mut held), repeat);
        assert_eq!(rig.time - pressed, REPEAT_DELAY + REPEAT_EVERY);
        assert_eq!(rig.press(&mut held), Mode);
    }
    for (line, expected) in [
        (CONFIRM, Confirm),
        (MODE, Mode),
        (RIGHT, Open),
        (LEFT, Back),
    ] {
        let mut rig = Rig::new(&[(140, line, true), (800, line, false), (850, UP, true)]);
        let mut held = None;
        assert_eq!(rig.press(&mut held), expected);
        assert_eq!(rig.press(&mut held), Up);
    }
}

#[test]
fn a_quick_direction_tap_does_not_wait_through_the_repeat_delay() {
    let mut rig = Rig::new(&[(140, DOWN, true), (170, DOWN, false), (320, MODE, true)]);
    let mut held = None;
    assert_eq!(rig.press(&mut held), ButtonEvent::Down);
    assert_eq!(rig.press(&mut held), ButtonEvent::Mode);
    assert_eq!(rig.time, ms(340));
}
