#![no_std]
//! The signer's controls, shared by the Pi and the STM32 kit: eyes-free PIN
//! entry, the review's press qualifier ([`press`]), the PIN's settling rule
//! ([`settle`]) and, for the kit, the source that turns a sampler's
//! time-stamped level changes into both ([`lines`]).
//!
//! Lines are named by their bit in a sample of the controls' levels: up,
//! right, down, left, the switch's centre (unused), Mode and Confirm.
use zeroize::Zeroizing;
pub mod lines;
pub mod press;
#[cfg(feature = "replay")]
pub mod replay;
pub mod settle;
pub mod token_pin;

#[cfg(test)]
extern crate std;

pub const UP: u8 = 0;
pub const RIGHT: u8 = 1;
pub const DOWN: u8 = 2;
pub const LEFT: u8 = 3;
pub const CENTRE: u8 = 4;
pub const MODE: u8 = 5;
pub const CONFIRM: u8 = 6;

/// Prototype sequence length.
pub const PIN_LENGTH: usize = 9;
const MODE_MASK: u8 = 1 << MODE;

/// How long the full count stays on screen before the next prompt.
pub const PIN_COMPLETE_PAUSE: core::time::Duration = core::time::Duration::from_millis(500);

pub type Sequence = Zeroizing<[u8; PIN_LENGTH]>;

pub enum EntryEvent {
    Pending,
    /// A direction was accepted on release. Carries only the total so far.
    Progress(usize),
    Restart,
    Complete(Sequence),
}

/// Receives debounced switch levels. Bits 0 through 6 are up, right, down,
/// left, unused, Mode and Confirm. Zero means all controls are released.
#[derive(Default)]
pub struct PinEntry {
    ready: bool,
    contacts: u8,
    sequence: Sequence,
    used: usize,
}

impl PinEntry {
    /// Ignore anything held on entry. Collect all contacts until the next
    /// neutral sample so a hold counts once and a chord counts zero times.
    pub fn sample(&mut self, down: u8) -> EntryEvent {
        if !self.ready {
            self.ready = down == 0;
            return EntryEvent::Pending;
        }
        if down != 0 {
            self.contacts |= down;
            return EntryEvent::Pending;
        }
        match core::mem::take(&mut self.contacts) {
            MODE_MASK => {
                *self = Self::default();
                return EntryEvent::Restart;
            }
            symbol @ (1 | 2 | 4 | 8) => {
                self.sequence[self.used] = symbol;
                self.used += 1;
                if self.used == PIN_LENGTH {
                    let sequence = core::mem::take(&mut self.sequence);
                    *self = Self::default();
                    return EntryEvent::Complete(sequence);
                }
                return EntryEvent::Progress(self.used);
            }
            _ => {}
        }
        EntryEvent::Pending
    }
}

/// The count screen's text, as the Pi shows it: how many moves are in,
/// never which.
pub fn write_pin_count(
    out: &mut impl core::fmt::Write,
    accepted: usize,
    prompt: &str,
) -> core::fmt::Result {
    write!(out, "{accepted}/{PIN_LENGTH} moves. {prompt}")
}

pub const PRACTICE_SET: &str = "Practice only. Set 9 joystick actions. Mode restarts.";
pub const PRACTICE_REPEAT: &str = "Repeat the 9 actions to open the sample review.";
pub const PRACTICE_NO_MATCH: &str = "No match. Repeat your 9 practice actions. Mode restarts.";

/// The practice trial: set a sequence, then repeat it until it matches.
pub fn verify_practice_sequence<E>(
    mut enter: impl FnMut(&str) -> Result<Sequence, E>,
) -> Result<(), E> {
    let enrolled = enter(PRACTICE_SET)?;
    let mut prompt = PRACTICE_REPEAT;
    loop {
        if enter(prompt)? == enrolled {
            return Ok(());
        }
        prompt = PRACTICE_NO_MATCH;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(entry: &mut PinEntry, samples: &[u8]) {
        for &sample in samples {
            assert!(matches!(entry.sample(sample), EntryEvent::Pending));
        }
    }

    fn complete(entry: &mut PinEntry) {
        let expected = [8, 8, 1, 2, 4, 8, 1, 4, 2];
        for (i, &symbol) in expected[..PIN_LENGTH - 1].iter().enumerate() {
            pending(entry, &[symbol, symbol]);
            assert!(matches!(entry.sample(0), EntryEvent::Progress(n) if n == i + 1));
            pending(entry, &[0, 0, 1, 3, 0, 64, 0]);
        }
        pending(entry, &[expected[PIN_LENGTH - 1]]);
        match entry.sample(0) {
            EntryEvent::Complete(sequence) => assert_eq!(*sequence, expected),
            _ => panic!("expected full PIN on release"),
        }
    }

    #[test]
    fn held_on_entry_chords_and_confirm_do_not_enter_symbols() {
        let mut entry = PinEntry::default();
        pending(&mut entry, &[16, 0, 16, 0, 1, 3, 2, 0, 64, 0, 32 | 4, 0]);
        complete(&mut entry);
    }

    #[test]
    fn restart_and_completion_clear_the_previous_entry() {
        let mut entry = PinEntry::default();
        pending(&mut entry, &[0, 4]);
        assert!(matches!(entry.sample(0), EntryEvent::Progress(1)));
        pending(&mut entry, &[4]);
        assert!(matches!(entry.sample(0), EntryEvent::Progress(2)));
        pending(&mut entry, &[32]);
        assert!(matches!(entry.sample(0), EntryEvent::Restart));
        pending(&mut entry, &[8, 0]);
        complete(&mut entry);
        pending(&mut entry, &[1, 0]);
        complete(&mut entry);
    }

    #[test]
    fn mismatch_requires_another_complete_entry() {
        let correct = [1, 1, 2, 4, 8, 4, 1, 2, 8];
        let mut entries = [correct, [2; PIN_LENGTH], correct].into_iter();
        let mut prompts = std::vec::Vec::new();
        verify_practice_sequence(|prompt| {
            prompts.push(std::string::String::from(prompt));
            Ok::<_, ()>(Sequence::new(entries.next().unwrap()))
        })
        .unwrap();
        assert_eq!(prompts, [PRACTICE_SET, PRACTICE_REPEAT, PRACTICE_NO_MATCH]);
        assert!(entries.next().is_none());
    }

    #[test]
    fn the_count_text_is_the_pis() {
        let mut s = std::string::String::new();
        write_pin_count(&mut s, 3, "Go.").unwrap();
        assert_eq!(s, "3/9 moves. Go.");
    }
}
