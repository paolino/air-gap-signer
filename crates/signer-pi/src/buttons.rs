//! `Buttons` on the TFT bonnet's GPIO lines. Which press counts is decided
//! by `panel_input::press`, shared with the STM32 kit; this module maps the
//! bonnet's GPIO lines to its line bits and reads the kernel's edges.

use signer_hal::HalError;

pub use panel_input::press::{DEBOUNCE, POLL, REPEAT_DELAY, REPEAT_EVERY, SETTLE};

/// The GPIO line of each mapped control, in the order `pin_contacts`
/// reports them (the recovery keyboard's order). The joystick press (4) is
/// unmapped.
pub const LINES: [u32; 6] = [5, 6, 17, 22, 23, 27];

/// Each GPIO line's `panel-input` bit.
pub const BITS: [(u32, u8); 6] = {
    use panel_input::{CONFIRM, DOWN, LEFT, MODE, RIGHT, UP};
    [
        (5, CONFIRM),
        (6, MODE),
        (17, UP),
        (22, DOWN),
        (23, RIGHT),
        (27, LEFT),
    ]
};

/// The `panel-input` bit of a GPIO line.
pub fn bit_for(line: u32) -> Option<u8> {
    BITS.iter().find(|&&(l, _)| l == line).map(|&(_, bit)| bit)
}

/// The GPIO line of a `panel-input` bit.
pub fn line_for(bit: u8) -> Option<u32> {
    BITS.iter().find(|&&(_, b)| b == bit).map(|&(line, _)| line)
}

/// `pin_contacts` (bits in [`LINES`] order) as `panel-input` levels.
pub fn levels_of_contacts(contacts: u8) -> u8 {
    LINES.iter().enumerate().fold(0, |levels, (i, &line)| {
        levels | ((contacts >> i) & 1) << bit_for(line).unwrap_or(panel_input::CENTRE)
    })
}

fn unmapped(what: impl std::fmt::Display) -> HalError {
    HalError::Button(format!("unmapped control {what}"))
}

#[cfg(target_os = "linux")]
pub use gpio::{Abort, GpioButtons};

#[cfg(target_os = "linux")]
mod gpio {
    use super::*;
    use gpiocdev::line::{Bias, EdgeDetection, EdgeKind, EventClock, Value, Values};
    use gpiocdev::Request;
    use panel_input::press::{wait_with_repeat, Edge, EdgeSource, Held};
    use rustix::time::{clock_gettime, ClockId};
    use std::time::{Duration, Instant};

    const ABORT_POLL: Duration = Duration::from_millis(200);

    pub type Abort = Box<dyn FnMut() -> Option<HalError>>;

    pub struct GpioButtons {
        request: Request,
        held: Option<Held>,
        abort: Option<Abort>,
    }

    impl GpioButtons {
        pub fn open(chip: &str) -> Result<Self, HalError> {
            let request = Request::builder()
                .on_chip(chip)
                .with_consumer("signer-pi")
                .with_lines(&LINES)
                .as_input()
                .with_bias(Bias::PullUp)
                .with_event_clock(EventClock::Monotonic)
                .with_edge_detection(EdgeDetection::BothEdges)
                .request()
                .map_err(|e| HalError::Button(format!("{chip}: {e}")))?;
            Ok(Self {
                request,
                held: None,
                abort: None,
            })
        }

        /// Snapshot all active-low contacts for the timed recovery keyboard.
        pub fn pin_contacts(&mut self) -> Result<u8, HalError> {
            if let Some(error) = self.abort.as_mut().and_then(|check| check()) {
                return Err(error);
            }
            let mut values = Values::from_offsets(&LINES);
            self.request.values(&mut values).map_err(gpio_error)?;
            Ok(LINES.iter().enumerate().fold(0, |mask, (bit, line)| {
                mask | (u8::from(values.get(*line) == Some(Value::Inactive)) << bit)
            }))
        }

        pub fn set_abort(&mut self, abort: Option<Abort>) {
            self.abort = abort;
        }
    }

    fn gpio_error(e: gpiocdev::Error) -> HalError {
        HalError::Button(e.to_string())
    }

    impl EdgeSource for GpioButtons {
        type Error = HalError;

        fn now(&mut self) -> Result<Duration, HalError> {
            Duration::try_from(clock_gettime(ClockId::Monotonic))
                .map_err(|_| HalError::Button("invalid monotonic clock".into()))
        }

        fn edge_within(&mut self, timeout: Duration) -> Result<Option<Edge>, HalError> {
            let start = Instant::now();
            loop {
                if let Some(error) = self.abort.as_mut().and_then(|check| check()) {
                    return Err(error);
                }
                let remaining = timeout.saturating_sub(start.elapsed());
                if self
                    .request
                    .wait_edge_event(remaining.min(ABORT_POLL))
                    .map_err(gpio_error)?
                {
                    let event = self.request.read_edge_event().map_err(gpio_error)?;
                    return Ok(Some(Edge {
                        line: bit_for(event.offset).ok_or_else(|| unmapped(event.offset))?,
                        at: Duration::from_nanos(event.timestamp_ns),
                        down: event.kind == EdgeKind::Falling,
                    }));
                }
                if start.elapsed() >= timeout {
                    return Ok(None);
                }
            }
        }

        fn pressed(&mut self, bit: u8) -> Result<bool, HalError> {
            let line = line_for(bit).ok_or_else(|| unmapped(bit))?;
            let mut values = Values::from_offsets(&[line]);
            self.request.values(&mut values).map_err(gpio_error)?;
            Ok(values.get(line) == Some(Value::Inactive))
        }

        fn released(&mut self) -> Result<bool, HalError> {
            let mut values = Values::from_offsets(&LINES);
            self.request.values(&mut values).map_err(gpio_error)?;
            Ok(LINES
                .iter()
                .all(|&line| values.get(line) == Some(Value::Active)))
        }
    }

    impl signer_hal::Buttons for GpioButtons {
        fn wait_event(&mut self) -> Result<signer_hal::ButtonEvent, HalError> {
            let mut held = self.held.take();
            let event =
                wait_with_repeat(self, &mut held, |_, duration| std::thread::sleep(duration));
            self.held = held;
            event
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use panel_input::press::event_for;
    use signer_hal::ButtonEvent::*;

    #[test]
    fn the_bonnets_six_lines_give_the_review_events_they_gave_before() {
        assert_eq!(
            LINES.map(|line| bit_for(line).and_then(event_for)),
            [Confirm, Mode, Up, Down, Open, Back].map(Some)
        );
        assert_eq!(bit_for(4), None);
        assert_eq!(bit_for(9), None);
        for (line, bit) in BITS {
            assert_eq!(line_for(bit), Some(line));
        }
    }
}
