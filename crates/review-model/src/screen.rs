//! What the review writes for a display to draw.

/// What a screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenKind {
    /// The entries of one level of the tree.
    Overview,
    /// One entry in full, a page at a time.
    Detail,
}

/// How a row is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowMarks {
    /// The first row of every screen: the branch and the status.
    pub header: bool,
    /// The cursor is on this row.
    pub selected: bool,
    /// Something here, or under it, still has to be shown before Confirm
    /// counts; drawn in its own colour.
    pub pending: bool,
    /// Accepted without being read (here or in a branch above); drawn
    /// apart from what was actually seen.
    pub waived: bool,
}

/// A display, or anything else that takes a screen row by row.
///
/// A screen is `begin`, then the header row, then the body rows. A row is
/// `begin_row`, its text in one or more pieces, `end_row`. The text of a
/// row is at most the grid's columns long; every character is printable
/// ASCII except `…` and `›`.
pub trait Screen {
    fn begin(&mut self, kind: ScreenKind);
    fn begin_row(&mut self, marks: RowMarks);
    fn text(&mut self, piece: &str);
    fn end_row(&mut self);
}
