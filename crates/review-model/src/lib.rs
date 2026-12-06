//! The transaction review a user goes through before approving, shared by
//! the Raspberry Pi signer and the STM32 controller.
//!
//! The review is the JSON text an interpreter wrote (on the controller, the
//! streaming decoder). It is browsed as a tree. The header is the branch
//! from the root to the level shown (`outputs›_0`, or `REVIEW` at the
//! root); below it are that level's entries, and under each group its own
//! entries, indented one level. Moving right on a group goes into it; on a
//! value, or a group whose name is cut, it shows the entry in full. Moving
//! left goes back up.
//!
//! A value too long for its row is cut in the middle with `…`. Confirm is
//! accepted only once every entry has been on screen and every cut entry
//! has been shown whole or read to its end, or accepted unread with #5:
//! nothing the user approves can stay hidden in an unvisited branch or
//! behind an ellipsis.
//!
//! The model keeps nothing but the text, three bits per entry in a buffer
//! the caller passes in ([`state_bytes`]), and the path to the level shown.
//! It does not link `alloc`. Screens are written through a [`Screen`].
#![no_std]
#![forbid(unsafe_code)]

mod json;
mod review;
mod screen;
mod text;
#[cfg(feature = "walk")]
pub mod walk;

pub use review::{state_bytes, Review, ReviewError, UnreadPage};
pub use screen::{RowMarks, Screen, ScreenKind};

/// A user input during review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonEvent {
    Confirm,
    Reject,
    Up,
    Down,
    /// Up or down repeated while the joystick is held: like `Up` and
    /// `Down`, but the cursor stops at the first and last row instead of
    /// wrapping around.
    UpHeld,
    DownHeld,
    /// Enter the selected group, or show the selected value in full
    /// (joystick right).
    Open,
    /// Go back up one level (joystick left).
    Back,
    /// Switch to the next mode of the session.
    Mode,
}

/// What the review ended with, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Confirmed,
    Rejected,
}

/// Smallest grid a review is shown on: enough for a key and a value tail,
/// and a header plus three rows.
pub const MIN_COLS: usize = 16;
pub const MIN_ROWS: usize = 4;

/// Separates the segments of the branch in the header.
pub const GROUP_MARK: char = '›';

/// Deepest nesting of lists and objects a review may have: what
/// `serde_json` accepted on the Pi before this crate.
pub const MAX_DEPTH: usize = 127;
