//! The PIN's settling rule, from the Pi's key trial: a reading of at most
//! one contact is passed on only once it has stood for [`DEBOUNCE`]; a
//! chord is passed on at once, so even a brief overlap voids the move.
use crate::press::DEBOUNCE;
use core::time::Duration;

#[derive(Default)]
pub struct Settle {
    previous: Option<u8>,
    since: Duration,
}

impl Settle {
    /// The contacts read at `now`, passed on if they have settled.
    pub fn sample(&mut self, contacts: u8, now: Duration) -> Option<u8> {
        if self.previous != Some(contacts) {
            self.previous = Some(contacts);
            self.since = now;
        }
        if contacts.count_ones() <= 1 && now.saturating_sub(self.since) < DEBOUNCE {
            return None;
        }
        Some(contacts)
    }

    /// When the last reading would first be passed on.
    pub fn passes_at(&self) -> Option<Duration> {
        let contacts = self.previous?;
        Some(if contacts.count_ones() <= 1 {
            self.since + DEBOUNCE
        } else {
            self.since
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t: u64) -> Duration {
        Duration::from_millis(t)
    }

    #[test]
    fn one_contact_passes_after_standing_for_the_debounce() {
        let mut s = Settle::default();
        assert_eq!(s.sample(1, ms(0)), None);
        assert_eq!(s.sample(1, ms(19)), None);
        assert_eq!(s.passes_at(), Some(DEBOUNCE));
        assert_eq!(s.sample(1, ms(20)), Some(1));
        assert_eq!(s.sample(1, ms(500)), Some(1));
    }

    #[test]
    fn a_change_starts_the_wait_again_and_release_settles_too() {
        let mut s = Settle::default();
        s.sample(4, ms(0));
        assert_eq!(s.sample(0, ms(10)), None);
        assert_eq!(s.sample(0, ms(29)), None);
        assert_eq!(s.passes_at(), Some(ms(30)));
        assert_eq!(s.sample(0, ms(30)), Some(0));
    }

    #[test]
    fn a_chord_passes_at_once() {
        let mut s = Settle::default();
        s.sample(1, ms(0));
        assert_eq!(s.sample(3, ms(5)), Some(3));
        assert_eq!(s.passes_at(), Some(ms(5)));
    }
}
