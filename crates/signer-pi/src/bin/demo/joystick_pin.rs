//! Volatile, disposable PIN trial for the prototype bonnet: the trial and
//! its settling rule are `panel_input`'s, shared with the STM32 kit.
use gpiocdev::line::{Bias, Value, Values};
use gpiocdev::Request;
use panel_input::settle::Settle;
use panel_input::{verify_practice_sequence, EntryEvent, PinEntry, Sequence};
use signer_hal::{Display, HalError};
use signer_pi::buttons::{BITS, POLL, SETTLE};
use signer_pi::display::show_pin_count;
use std::thread;
use std::time::Instant;

fn gpio_error(e: gpiocdev::Error) -> HalError {
    HalError::Button(e.to_string())
}

struct Pad {
    request: Request,
    values: Values,
}

impl Pad {
    fn open(chip: &str) -> Result<Self, HalError> {
        let lines = BITS.map(|(line, _)| line);
        let request = Request::builder()
            .on_chip(chip)
            .with_consumer("signer-pi-panel-demo")
            .with_lines(&lines)
            .as_input()
            .with_bias(Bias::PullUp)
            .request()
            .map_err(gpio_error)?;
        Ok(Self {
            request,
            values: Values::from_offsets(&lines),
        })
    }

    fn down(&mut self) -> Result<u8, HalError> {
        self.request.values(&mut self.values).map_err(gpio_error)?;
        Ok(BITS.iter().fold(0, |mask, &(line, bit)| {
            mask | (u8::from(self.values.get(line) == Some(Value::Inactive)) << bit)
        }))
    }

    fn enter(&mut self, display: &mut impl Display, prompt: &str) -> Result<Sequence, HalError> {
        loop {
            show_pin_count(display, prompt, 0)?;
            thread::sleep(SETTLE);
            let mut entry = PinEntry::default();
            let mut settle = Settle::default();
            let start = Instant::now();
            loop {
                let Some(contacts) = settle.sample(self.down()?, start.elapsed()) else {
                    thread::sleep(POLL);
                    continue;
                };
                match entry.sample(contacts) {
                    EntryEvent::Pending => thread::sleep(POLL),
                    EntryEvent::Progress(count) => show_pin_count(display, prompt, count)?,
                    EntryEvent::Restart => break,
                    EntryEvent::Complete(sequence) => {
                        show_pin_count(display, prompt, panel_input::PIN_LENGTH)?;
                        return Ok(sequence);
                    }
                }
            }
        }
    }
}

pub(super) fn trial(chip: &str, display: &mut impl Display) -> Result<(), HalError> {
    let mut pad = Pad::open(chip)?;
    verify_practice_sequence(|prompt| pad.enter(display, prompt))
}
