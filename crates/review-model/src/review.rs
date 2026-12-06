//! The review's state and its button handling.

use core::marker::PhantomData;

use crate::{ButtonEvent, Outcome, Screen};

/// Why a review cannot start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewError {
    /// The display's text grid cannot hold a review.
    GridTooSmall { cols: usize, rows: usize },
    /// There is nothing to review: approving it would approve unseen bytes.
    Empty,
    /// The text is not JSON the review can show: `at` is the byte where it
    /// goes wrong.
    Malformed { at: usize, reason: &'static str },
    /// The text is longer than `u32::MAX` bytes.
    TextTooLong,
    /// The entry bits passed in are fewer than [`state_bytes`] asks for.
    BitsTooShort { need: usize },
}

impl core::fmt::Display for ReviewError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::GridTooSmall { cols, rows } => write!(
                f,
                "a {cols}x{rows} text grid is too small to review on (need {}x{})",
                crate::MIN_COLS,
                crate::MIN_ROWS
            ),
            Self::Empty => write!(f, "the transaction has no fields to review"),
            Self::Malformed { at, reason } => {
                write!(f, "the review is not valid JSON at byte {at}: {reason}")
            }
            Self::TextTooLong => write!(f, "the review is longer than {} bytes", u32::MAX),
            Self::BitsTooShort { need } => {
                write!(f, "the review needs {need} bytes of entry state")
            }
        }
    }
}

/// Bytes of entry state a text of `text_len` bytes needs: three bits for
/// each of at most ⌊(text_len + 1) / 2⌋ entries.
pub const fn state_bytes(text_len: usize) -> usize {
    (3 * text_len.div_ceil(2) + 7) / 8
}

/// A page of the guided reading: an entry still to read, shown in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreadPage {
    page: u32,
}

pub struct Review<'t, 's> {
    _text: PhantomData<&'t str>,
    _bits: PhantomData<&'s mut [u8]>,
}

impl<'t, 's> Review<'t, 's> {
    /// `cols` × `rows` is the text grid of the display; the first row is
    /// the header. `bits` holds at least `state_bytes(text.len())` bytes.
    pub fn new(
        _text: &'t str,
        _cols: usize,
        _rows: usize,
        _bits: &'s mut [u8],
    ) -> Result<Self, ReviewError> {
        Err(ReviewError::Malformed {
            at: 0,
            reason: "not implemented",
        })
    }

    /// Text rows on the screen, the header included.
    pub fn screen_rows(&self) -> usize {
        0
    }

    /// Entries never shown, plus entries still cut with `…`: all must be
    /// shown, or accepted unread, before Confirm counts.
    pub fn remaining(&self) -> usize {
        0
    }

    pub fn handle(&mut self, _event: ButtonEvent) -> Outcome {
        Outcome::Continue
    }

    pub fn view(&self, _screen: &mut impl Screen) {}

    /// The first page of the first entry still to read, in the order of
    /// the text.
    pub fn first_unread(&self) -> Option<UnreadPage> {
        None
    }

    pub fn unread_view(&self, _page: &UnreadPage, _screen: &mut impl Screen) {}

    /// The next page of the guided reading; reading an entry's last page
    /// counts it as read.
    pub fn advance_unread(&mut self, _page: UnreadPage) -> Option<UnreadPage> {
        None
    }
}
