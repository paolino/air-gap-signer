//! Turning switch edges into review events: the Pi's qualifier, moved here
//! from `signer-pi` so the kit runs the same code. Lines are named by
//! their bit (see the crate's constants).
use core::time::Duration;
use review_model::ButtonEvent;

pub use crate::{CENTRE, CONFIRM, DOWN, LEFT, MODE, RIGHT, UP};

/// fbtft refreshes the Pi's panel at most every 1/fps (40 ms at the
/// overlay's 25 fps) and a full 240×240 transfer takes about as long again;
/// 100 ms is the settling allowance after a screen, without panel
/// acknowledgement. It also discards a press queued while the screen
/// changed, on the kit as on the Pi.
pub const SETTLE: Duration = Duration::from_millis(100);
/// A switch must settle for this long before a press counts.
pub const DEBOUNCE: Duration = Duration::from_millis(20);
/// How often the Pi looks again while a control is still held.
pub const POLL: Duration = Duration::from_millis(10);
pub const REPEAT_DELAY: Duration = Duration::from_millis(400);
pub const REPEAT_EVERY: Duration = Duration::from_millis(120);
const ABORT_POLL: Duration = Duration::from_millis(200);

/// The six mapped lines.
pub const LINES: [u8; 6] = [UP, RIGHT, DOWN, LEFT, MODE, CONFIRM];

/// The event a press of `line` gives, if any. The switch's centre is not
/// mapped.
pub fn event_for(line: u8) -> Option<ButtonEvent> {
    match line {
        UP => Some(ButtonEvent::Up),
        RIGHT => Some(ButtonEvent::Open),
        DOWN => Some(ButtonEvent::Down),
        LEFT => Some(ButtonEvent::Back),
        MODE => Some(ButtonEvent::Mode),
        CONFIRM => Some(ButtonEvent::Confirm),
        _ => None,
    }
}

/// A raw switch transition, at the time the contact moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub line: u8,
    pub down: bool,
    pub at: Duration,
}

/// Where edges come from: the Pi's kernel, or the kit's sampler.
pub trait EdgeSource {
    type Error;
    fn now(&mut self) -> Result<Duration, Self::Error>;
    /// The next edge, if one comes within `timeout`.
    fn edge_within(&mut self, timeout: Duration) -> Result<Option<Edge>, Self::Error>;
    /// Every mapped line is up.
    fn released(&mut self) -> Result<bool, Self::Error>;
    fn pressed(&mut self, line: u8) -> Result<bool, Self::Error>;
}

/// A direction held down, repeating.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    line: u8,
    delay: Duration,
}

/// Qualify a neutral interval before opening input. Recheck the levels after
/// taking the timestamp so a control held across the boundary cannot qualify.
fn arm<S: EdgeSource>(source: &mut S) -> Result<Duration, S::Error> {
    loop {
        if !source.released()? {
            source.edge_within(ABORT_POLL)?;
            continue;
        }
        if source.edge_within(DEBOUNCE)?.is_none() {
            let at = source.now()?;
            if source.released()? {
                return Ok(at);
            }
        }
    }
}

fn wait_fresh<S: EdgeSource>(source: &mut S) -> Result<(u8, ButtonEvent), S::Error> {
    loop {
        let armed = arm(source)?;
        let mut candidate = None;
        loop {
            let timeout = if candidate.is_some() {
                DEBOUNCE
            } else {
                ABORT_POLL
            };
            match source.edge_within(timeout)? {
                // An edge can be delivered after the screen change. Its
                // occurrence time determines which screen owns it.
                Some(edge) if edge.at <= armed => break,
                Some(edge) => {
                    if candidate.is_some_and(|line| line != edge.line) {
                        break; // Two controls overlapped. Wait for neutral.
                    }
                    candidate = edge.down.then_some(edge.line);
                }
                None => {
                    if let Some(line) = candidate {
                        if let Some(event) = event_for(line) {
                            if source.pressed(line)? {
                                return Ok((line, event));
                            }
                        }
                        break;
                    }
                }
            }
        }
    }
}

/// The next review event: a repeat of a held up or down, or, after
/// `settle` has waited [`SETTLE`], a fresh press.
pub fn wait_with_repeat<S: EdgeSource>(
    source: &mut S,
    held: &mut Option<Held>,
    settle: impl FnOnce(&mut S, Duration),
) -> Result<ButtonEvent, S::Error> {
    if let Some(previous) = held.take() {
        if source.pressed(previous.line)?
            && source.edge_within(previous.delay)?.is_none()
            && source.pressed(previous.line)?
        {
            *held = Some(Held {
                delay: REPEAT_EVERY,
                ..previous
            });
            return Ok(if previous.line == UP {
                ButtonEvent::UpHeld
            } else {
                ButtonEvent::DownHeld
            });
        }
    }
    settle(source, SETTLE);
    let (line, event) = wait_fresh(source)?;
    if matches!(event, ButtonEvent::Up | ButtonEvent::Down) {
        *held = Some(Held {
            line,
            delay: REPEAT_DELAY,
        });
    }
    Ok(event)
}

#[cfg(test)]
mod tests;
