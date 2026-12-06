//! The review's state and its button handling.
//!
//! The tree is the JSON text itself. An entry is a [`Node`]: where it
//! starts and its rank in the order of the text. Per entry the model keeps
//! three bits, by rank: *seen* (it has been on screen), *opened* (shown
//! whole, or read to its last page) and *accepted* (#5 accepted it
//! unread). An entry is *covered* when it or an ancestor is accepted; the
//! *seen* and *opened* bits of a covered entry never change, so undoing an
//! acceptance gives back the state from before it.

use crate::json::{self, first_child, next_sibling, value_at, Descendants, Node, ROOT};
use crate::text::{self, ellipsized, spaces, width, Clip, Out};
use crate::{ButtonEvent, Outcome, RowMarks, Screen, ScreenKind, GROUP_MARK, MAX_DEPTH};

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

impl core::error::Error for ReviewError {}

/// Bytes of entry state a text of `text_len` bytes needs: three bits for
/// each of at most ⌊(text_len + 1) / 2⌋ entries (a value holding n entries
/// is at least 2n − 1 bytes long).
pub const fn state_bytes(text_len: usize) -> usize {
    (3 * text_len.div_ceil(2)).div_ceil(8)
}

/// A page of the guided reading: an entry still to read, shown in full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnreadPage {
    node: Node,
    page: u32,
}

/// The name of the root in the header.
const ROOT_NAME: &str = "REVIEW";

/// Columns a nested entry is indented by.
const INDENT: u32 = 2;

/// Shortest value tail worth showing after a key; below this the whole
/// `key: value` is cut instead.
const MIN_VALUE: u32 = 8;

/// Levels a review can go into: each goes two deeper.
const LEVELS: usize = MAX_DEPTH / 2 + 1;

const SEEN: u32 = 0;
const OPENED: u32 = 1;
const ACCEPTED: u32 = 2;

/// A row of the level shown: an entry of the level (`depth` 0), or an
/// entry of one of its groups (`depth` 1, under `parent`).
#[derive(Debug, Clone, Copy)]
struct Row {
    node: Node,
    parent: Node,
    depth: u8,
    index: u32,
}

/// Whose branch a header shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The level shown.
    At,
    /// The selected entry.
    Selected,
    /// Any entry.
    Any(Node),
}

/// A level left behind by going into a group.
#[derive(Debug, Clone, Copy)]
struct Level {
    at: Node,
    via: Node,
    covered: bool,
    cursor: u32,
    top: u32,
}

const NO_NODE: Node = Node {
    start: 0,
    rank: 0,
    item: ROOT,
};

const NO_LEVEL: Level = Level {
    at: NO_NODE,
    via: NO_NODE,
    covered: false,
    cursor: 0,
    top: 0,
};

/// A short status, built without allocating.
struct Status {
    buf: [u8; 32],
    len: usize,
}

impl Status {
    fn new() -> Self {
        Self {
            buf: [0; 32],
            len: 0,
        }
    }
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Out for Status {
    fn put(&mut self, c: char) {
        if self.len < self.buf.len() && c.is_ascii() {
            self.buf[self.len] = c as u8;
            self.len += 1;
        }
    }
}

pub struct Review<'t, 's> {
    text: &'t [u8],
    bits: &'s mut [u8],
    cols: u32,
    rows: u32,
    root: Node,
    /// The group whose entries are shown.
    at: Node,
    /// The heading `at` is listed under, one level up (the root at the root).
    via: Node,
    /// Whether `at` or one of its ancestors is accepted.
    covered: bool,
    cursor: Row,
    /// The first row on screen.
    top: Row,
    /// `Some(page)` while the selected entry is shown in full.
    detail: Option<u32>,
    /// The levels left behind by going into a group.
    levels: [Level; LEVELS],
    depth: usize,
    /// Entries accepted.
    waivers: u32,
    /// Entries not covered and never shown, or still cut.
    remaining: u32,
}

/// The review itself, apart from the text and the entry bits: the levels gone
/// into ([`LEVELS`] of 36 bytes) and about 150 bytes more, on a 32-bit target.
#[cfg(target_pointer_width = "32")]
const _: () = assert!(core::mem::size_of::<Review>() <= 2_560);

impl<'t, 's> Review<'t, 's> {
    /// `cols` × `rows` is the text grid of the display; the first row is
    /// the header. `bits` holds at least `state_bytes(text.len())` bytes.
    pub fn new(
        text: &'t str,
        cols: usize,
        rows: usize,
        bits: &'s mut [u8],
    ) -> Result<Self, ReviewError> {
        let t = text.as_bytes();
        if u32::try_from(t.len()).is_err() {
            return Err(ReviewError::TextTooLong);
        }
        json::check(t).map_err(|(at, reason)| ReviewError::Malformed { at, reason })?;
        if cols < crate::MIN_COLS || rows < crate::MIN_ROWS {
            return Err(ReviewError::GridTooSmall { cols, rows });
        }
        let need = state_bytes(t.len());
        let Some(bits) = bits.get_mut(..need) else {
            return Err(ReviewError::BitsTooShort { need });
        };
        bits.fill(0);
        let start = json::skip_ws(t, 0);
        let container = matches!(t[start], b'{' | b'[');
        if container && !json::is_group_at(t, start) {
            return Err(ReviewError::Empty);
        }
        let entries = if container {
            json::skip_count(t, start).1 - 1
        } else {
            1
        };
        let root = Node {
            start: start as u32,
            rank: 0,
            item: ROOT,
        };
        let first = first_child(t, root, start).ok_or(ReviewError::Empty)?;
        let first = Row {
            node: first,
            parent: first,
            depth: 0,
            index: 0,
        };
        let mut review = Self {
            text: t,
            bits,
            cols: u32::try_from(cols).unwrap_or(u32::MAX),
            rows: u32::try_from(rows).unwrap_or(u32::MAX),
            root,
            at: root,
            via: root,
            covered: false,
            cursor: first,
            top: first,
            detail: None,
            levels: [NO_LEVEL; LEVELS],
            depth: 0,
            waivers: 0,
            remaining: entries,
        };
        review.cursor = review.first_stop();
        review.mark_shown();
        Ok(review)
    }

    /// Text rows on the screen, the header included.
    pub fn screen_rows(&self) -> usize {
        self.rows as usize
    }

    /// Entries never shown, plus entries still cut with `…`, not counting
    /// what is accepted: all must be shown before Confirm counts.
    pub fn remaining(&self) -> usize {
        self.remaining as usize
    }

    pub fn handle(&mut self, event: ButtonEvent) -> Outcome {
        use ButtonEvent::*;
        match (self.detail, event) {
            (_, Reject) => return Outcome::Rejected,
            (Some(page), Up | UpHeld) => self.show_page(page.saturating_sub(1)),
            (Some(page), Down | DownHeld) => {
                let last = self.pages(self.cursor.node) - 1;
                self.show_page((page + 1).min(last))
            }
            (Some(_), Back) => self.detail = None,
            (Some(_), Open) if self.expandable(self.cursor) => {
                self.detail = None;
                self.enter();
            }
            (Some(_), _) => {}
            (None, Up) => self.cursor = self.step_up(),
            (None, Down) => self.cursor = self.step_down(),
            (None, UpHeld) => self.cursor = self.held(false),
            (None, DownHeld) => self.cursor = self.held(true),
            (None, Open) => {
                let row = self.cursor;
                // A value, or any entry whose name is cut, opens in full
                // first; a nested group goes in; a heading, whose entries
                // are already listed under it, does nothing.
                if !self.is_group(row.node) || self.cut(row.node, self.row_covered(row)) {
                    self.show_page(0);
                } else if self.expandable(row) {
                    self.enter();
                }
            }
            (None, Back) => self.back(),
            // #5 on something accepted undoes it; on a branch or value
            // that still hides something it accepts it unread; anywhere
            // else it approves, once nothing is left.
            (None, Confirm) if self.accepted(self.cursor.node) => self.unwaive(),
            (None, Confirm) if self.pending(self.cursor) => self.waive(),
            (None, Confirm) if self.remaining == 0 => return Outcome::Confirmed,
            (None, _) => {}
        }
        if self.detail.is_none() {
            self.mark_shown();
        }
        Outcome::Continue
    }

    /// Write the screen to draw now.
    pub fn view(&self, screen: &mut impl Screen) {
        match self.detail {
            None => {
                screen.begin(ScreenKind::Overview);
                let mut status = Status::new();
                match (self.remaining, self.waivers) {
                    (0, 0) => status.str("done"),
                    (0, w) => {
                        text::number(&mut status, w);
                        status.str(" waived");
                    }
                    (n, _) => {
                        text::number(&mut status, n);
                        status.str(" left");
                    }
                }
                self.header(screen, Target::At, &status);
                let mut row = Some(self.top);
                for _ in 0..self.visible() {
                    let Some(r) = row else { break };
                    screen.begin_row(RowMarks {
                        header: false,
                        selected: r.index == self.cursor.index,
                        pending: self.pending(r),
                        waived: self.row_covered(r),
                    });
                    self.entry_text(screen, r);
                    screen.end_row();
                    row = self.next_row(r);
                }
            }
            Some(page) => {
                screen.begin(ScreenKind::Detail);
                let node = self.cursor.node;
                let mut status = Status::new();
                text::number(&mut status, page + 1);
                status.put('/');
                text::number(&mut status, self.pages(node));
                self.header(screen, Target::Selected, &status);
                self.page(screen, node, page);
            }
        }
    }

    /// The first page of the first entry still to read, in the order of
    /// the text.
    pub fn first_unread(&self) -> Option<UnreadPage> {
        let mut covered = [false; MAX_DEPTH + 2];
        for (node, depth) in Descendants::new(self.text, self.root) {
            let c = covered[depth - 1] || self.accepted(node);
            covered[depth] = c;
            if self.unread(node, c) {
                return Some(UnreadPage { node, page: 0 });
            }
        }
        None
    }

    /// A page of the guided reading, its status saying #5 goes on.
    pub fn unread_view(&self, entry: &UnreadPage, screen: &mut impl Screen) {
        screen.begin(ScreenKind::Detail);
        let mut status = Status::new();
        text::number(&mut status, entry.page + 1);
        status.put('/');
        text::number(&mut status, self.pages(entry.node));
        status.str(" #5 next");
        self.header(screen, Target::Any(entry.node), &status);
        self.page(screen, entry.node, entry.page);
    }

    /// The next page of the guided reading; reading an entry's last page
    /// counts it as read.
    pub fn advance_unread(&mut self, mut entry: UnreadPage) -> Option<UnreadPage> {
        entry.page += 1;
        if entry.page < self.pages(entry.node) {
            return Some(entry);
        }
        self.mark(entry.node, false, |r| {
            r.set(entry.node, SEEN);
            r.set(entry.node, OPENED);
        });
        self.first_unread()
    }

    // ---- The entry bits ------------------------------------------------

    fn bit(&self, n: Node, b: u32) -> bool {
        if n.rank == 0 {
            return false;
        }
        let i = ((n.rank - 1) * 3 + b) as usize;
        self.bits[i / 8] & (1 << (i % 8)) != 0
    }

    fn set(&mut self, n: Node, b: u32) {
        self.put(n, b, true);
    }

    fn put(&mut self, n: Node, b: u32, on: bool) {
        if n.rank == 0 {
            return;
        }
        let i = ((n.rank - 1) * 3 + b) as usize;
        if on {
            self.bits[i / 8] |= 1 << (i % 8);
        } else {
            self.bits[i / 8] &= !(1 << (i % 8));
        }
    }

    fn accepted(&self, n: Node) -> bool {
        self.bit(n, ACCEPTED)
    }

    /// Change `n`'s bits with `f`, keeping the count left up to date;
    /// `covered` says whether `n` is covered.
    fn mark(&mut self, n: Node, covered: bool, f: impl FnOnce(&mut Self)) {
        if covered {
            return;
        }
        let before = self.unread(n, false);
        f(self);
        let after = self.unread(n, false);
        match (before, after) {
            (true, false) => self.remaining -= 1,
            (false, true) => self.remaining += 1,
            _ => {}
        }
    }

    // ---- Entries -------------------------------------------------------

    fn is_group(&self, n: Node) -> bool {
        n.item == ROOT || json::is_group_at(self.text, value_at(self.text, n))
    }

    fn full_len(&self, n: Node) -> u32 {
        let group = self.is_group(n);
        width(|o| text::full(self.text, n, group, o))
    }

    /// Whether `n`'s whole text is longer than `room`, reading no further.
    fn wider(&self, n: Node, room: u32) -> bool {
        let group = self.is_group(n);
        text::exceeds(room, |o| text::full(self.text, n, group, o))
    }

    /// Too long for the narrowest (nested) row it can appear in: it counts
    /// as cut until shown whole.
    fn long(&self, n: Node) -> bool {
        self.wider(n, self.cols - INDENT)
    }

    fn cut(&self, n: Node, covered: bool) -> bool {
        !covered && !self.bit(n, OPENED) && self.long(n)
    }

    fn unread(&self, n: Node, covered: bool) -> bool {
        !covered && (!self.bit(n, SEEN) || self.cut(n, false))
    }

    /// Entries under `n` (`covered` says whether `n` is) still to show,
    /// stopping at the first when `first` is set.
    fn unread_under(&self, n: Node, covered: bool, first: bool) -> u32 {
        let mut cover = [false; MAX_DEPTH + 2];
        cover[0] = covered;
        let mut count = 0;
        for (node, depth) in Descendants::new(self.text, n) {
            let c = cover[depth - 1] || self.accepted(node);
            cover[depth] = c;
            if self.unread(node, c) {
                count += 1;
                if first {
                    break;
                }
            }
        }
        count
    }

    #[cfg(feature = "walk")]
    fn has_accepted_under(&self, n: Node) -> bool {
        Descendants::new(self.text, n).any(|(node, _)| self.accepted(node))
    }

    // ---- Rows of the level shown ----------------------------------------

    fn covered_above(&self, r: Row) -> bool {
        self.covered || (r.depth == 1 && self.accepted(r.parent))
    }

    fn row_covered(&self, r: Row) -> bool {
        self.covered_above(r) || self.accepted(r.node)
    }

    /// Whether the entry of `r`, or anything under it, still has to be
    /// shown.
    fn pending(&self, r: Row) -> bool {
        let covered = self.row_covered(r);
        self.cut(r.node, covered) || self.unread_under(r.node, covered, true) > 0
    }

    /// Whether `r` is a nested group, which right goes into.
    fn expandable(&self, r: Row) -> bool {
        r.depth == 1 && self.is_group(r.node)
    }

    /// Whether the cursor stops on `r`: every row but a heading, unless
    /// the heading's name is cut and unread.
    fn stops(&self, r: Row) -> bool {
        !(r.depth == 0 && self.is_group(r.node)) || self.cut(r.node, self.row_covered(r))
    }

    fn first_row(&self) -> Row {
        let node =
            first_child(self.text, self.at, value_at(self.text, self.at)).unwrap_or(self.root);
        Row {
            node,
            parent: node,
            depth: 0,
            index: 0,
        }
    }

    fn next_row(&self, r: Row) -> Option<Row> {
        let t = self.text;
        let index = r.index + 1;
        if r.depth == 0 {
            if let Some(g) = first_child(t, r.node, value_at(t, r.node)) {
                return Some(Row {
                    node: g,
                    parent: r.node,
                    depth: 1,
                    index,
                });
            }
        } else if let Some(s) = next_sibling(t, r.node).0 {
            return Some(Row {
                node: s,
                parent: r.parent,
                depth: 1,
                index,
            });
        }
        next_sibling(t, r.parent).0.map(|s| Row {
            node: s,
            parent: s,
            depth: 0,
            index,
        })
    }

    /// The row at `index`, read on from the nearest row known.
    fn row_at(&self, index: u32) -> Row {
        let mut r = if index >= self.cursor.index {
            self.cursor
        } else if index >= self.top.index {
            self.top
        } else {
            self.first_row()
        };
        while r.index < index {
            match self.next_row(r) {
                Some(next) => r = next,
                None => break,
            }
        }
        r
    }

    fn rows_from(&self, r: Row) -> impl Iterator<Item = Row> + '_ {
        core::iter::successors(Some(r), move |&r| self.next_row(r))
    }

    fn first_stop(&self) -> Row {
        let first = self.first_row();
        self.rows_from(first)
            .find(|&r| self.stops(r))
            .unwrap_or(first)
    }

    /// The next row the cursor stops on going down, wrapping around.
    fn step_down(&self) -> Row {
        let after = self.next_row(self.cursor);
        if let Some(r) = after.and_then(|a| self.rows_from(a).find(|&r| self.stops(r))) {
            return r;
        }
        self.rows_from(self.first_row())
            .take_while(|r| r.index <= self.cursor.index)
            .find(|&r| self.stops(r))
            .unwrap_or(self.cursor)
    }

    /// The next row the cursor stops on going up, wrapping around.
    fn step_up(&self) -> Row {
        let mut before = None;
        let mut last = None;
        for r in self.rows_from(self.first_row()) {
            if self.stops(r) {
                if r.index < self.cursor.index {
                    before = Some(r);
                } else {
                    last = Some(r);
                }
            }
        }
        before.or(last).unwrap_or(self.cursor)
    }

    /// The next row the cursor stops on, staying put at the last or first
    /// such row instead of wrapping.
    fn held(&self, down: bool) -> Row {
        if down {
            self.next_row(self.cursor)
                .and_then(|a| self.rows_from(a).find(|&r| self.stops(r)))
                .unwrap_or(self.cursor)
        } else {
            self.rows_from(self.first_row())
                .take_while(|r| r.index < self.cursor.index)
                .filter(|&r| self.stops(r))
                .last()
                .unwrap_or(self.cursor)
        }
    }

    fn visible(&self) -> u32 {
        self.rows - 1
    }

    /// Scroll only when the cursor would leave the window; scrolling up,
    /// keep the headings just above the cursor in view.
    fn follow(&mut self) {
        let visible = self.visible();
        if self.cursor.index < self.top.index {
            self.top = self.cursor;
            while self.top.index > 0 {
                let above = self.row_at(self.top.index - 1);
                if self.stops(above) || self.cursor.index - above.index >= visible {
                    break;
                }
                self.top = above;
            }
        } else if self.cursor.index >= self.top.index + visible {
            self.top = self.row_at(self.cursor.index + 1 - visible);
        }
    }

    /// Every entry on screen is seen; one shown whole needs no opening.
    fn mark_shown(&mut self) {
        self.follow();
        let mut row = Some(self.top);
        for _ in 0..self.visible() {
            let Some(r) = row else { break };
            let whole = !self.wider(r.node, self.cols - INDENT * u32::from(r.depth));
            self.mark(r.node, self.row_covered(r), |s| {
                s.set(r.node, SEEN);
                if whole {
                    s.set(r.node, OPENED);
                }
            });
            row = self.next_row(r);
        }
    }

    fn enter(&mut self) {
        let r = self.cursor;
        self.levels[self.depth] = Level {
            at: self.at,
            via: self.via,
            covered: self.covered,
            cursor: self.cursor.index,
            top: self.top.index,
        };
        self.depth += 1;
        self.covered = self.row_covered(r);
        self.at = r.node;
        self.via = r.parent;
        self.top = self.first_row();
        self.cursor = self.top;
        self.cursor = self.first_stop();
    }

    fn back(&mut self) {
        if self.depth == 0 {
            return;
        }
        self.depth -= 1;
        let level = self.levels[self.depth];
        self.at = level.at;
        self.via = level.via;
        self.covered = level.covered;
        self.top = self.first_row();
        self.cursor = self.top;
        self.top = self.row_at(level.top);
        self.cursor = self.row_at(level.cursor);
    }

    /// Accept the selected entry and everything under it unread.
    fn waive(&mut self) {
        let n = self.cursor.node;
        let lost = u32::from(self.unread(n, false)) + self.unread_under(n, false, false);
        self.set(n, ACCEPTED);
        self.waivers += 1;
        self.remaining -= lost;
    }

    /// Undo accepting the selected entry: what is under it is as it was,
    /// unless an ancestor still covers it.
    fn unwaive(&mut self) {
        let r = self.cursor;
        self.put(r.node, ACCEPTED, false);
        self.waivers -= 1;
        if !self.covered_above(r) {
            self.remaining +=
                u32::from(self.unread(r.node, false)) + self.unread_under(r.node, false, false);
        }
    }

    /// Show `page` of the selected entry; reaching its last page counts
    /// as having read it.
    fn show_page(&mut self, page: u32) {
        self.detail = Some(page);
        let r = self.cursor;
        if page + 1 == self.pages(r.node) {
            self.mark(r.node, self.row_covered(r), |s| s.set(r.node, OPENED));
        }
    }

    // ---- What is drawn -------------------------------------------------

    /// Rows of an entry in full: a group as its label wrapped; a value as
    /// its label and `:` wrapped, then the value wrapped one column in.
    fn page_rows(&self, n: Node) -> (u32, u32) {
        let t = self.text;
        if self.is_group(n) {
            let len = width(|o| {
                text::label(t, n, o);
            });
            return (len.div_ceil(self.cols).max(1), 0);
        }
        let mut has_label = false;
        let label = width(|o| has_label = text::label(t, n, o));
        let key_rows = if has_label {
            (label + 1).div_ceil(self.cols).max(1)
        } else {
            0
        };
        let value = width(|o| text::value(t, n, o));
        (key_rows, value.div_ceil(self.cols - 1).max(1))
    }

    fn pages(&self, n: Node) -> u32 {
        let (a, b) = self.page_rows(n);
        (a + b).div_ceil(self.visible())
    }

    fn page(&self, screen: &mut impl Screen, n: Node, page: u32) {
        let t = self.text;
        let group = self.is_group(n);
        let (key_rows, value_rows) = self.page_rows(n);
        let total = key_rows + value_rows;
        let first = page * self.visible();
        let cols = self.cols;
        let last = total.min(first + self.visible());
        let label_rows = if group { total } else { key_rows };
        for row in first..last.min(label_rows) {
            screen.begin_row(RowMarks::default());
            let mut c = Clip::new(screen, row * cols, cols);
            text::label(t, n, &mut c);
            if !group {
                c.put(':');
            }
            drop(c);
            screen.end_row();
        }
        // The value's rows on this page, from one reading of it.
        let from = first.max(label_rows);
        if from < last {
            let skip = (from - key_rows) * (cols - 1);
            text::value(
                t,
                n,
                &mut text::Rows::new(screen, skip, last - from, cols - 1),
            );
        }
    }

    /// An entry as one row, indented by its depth, cut in the value's
    /// middle when too long so the key stays readable.
    fn entry_text(&self, screen: &mut impl Screen, r: Row) {
        let t = self.text;
        let n = r.node;
        let pad = INDENT * u32::from(r.depth);
        let room = self.cols - pad;
        spaces(screen, pad);
        let group = self.is_group(n);
        if !self.wider(n, room) {
            text::full(t, n, group, &mut Clip::all(screen));
            return;
        }
        let mut has_label = false;
        let label = width(|o| has_label = text::label(t, n, o));
        if has_label && !group && label + 2 + MIN_VALUE <= room {
            text::label(t, n, &mut Clip::all(screen));
            screen.text(": ");
            let value = width(|o| text::value(t, n, o));
            ellipsized(screen, value, room - label - 2, |c| text::value(t, n, c));
        } else {
            let full = self.full_len(n);
            ellipsized(screen, full, room, |c| text::full(t, n, group, c));
        }
    }

    /// Call `f` on each entry from the top level down to `target`: from
    /// the levels gone into for the level shown and its selected entry,
    /// by walking the text down from the root for any other entry.
    fn path(&self, target: Target, mut f: impl FnMut(Node)) {
        let t = self.text;
        let target = match target {
            Target::Any(node) => node,
            Target::At | Target::Selected => {
                for level in &self.levels[1..self.depth.max(1)] {
                    f(level.via);
                    f(level.at);
                }
                if self.depth > 0 {
                    f(self.via);
                    f(self.at);
                }
                if target == Target::Selected {
                    if self.cursor.depth == 1 {
                        f(self.cursor.parent);
                    }
                    f(self.cursor.node);
                }
                return;
            }
        };
        if target.rank == 0 {
            return;
        }
        // Read the text in order up to `target`, keeping the entry open at
        // each depth: each byte before it is read once.
        let mut open = [self.root; MAX_DEPTH + 2];
        for (node, depth) in Descendants::new(t, self.root) {
            open[depth] = node;
            if node.rank == target.rank {
                open[1..=depth].iter().for_each(|&n| f(n));
                return;
            }
        }
    }

    /// The keys from the top to `target` (`outputs›_0`), or `REVIEW` at
    /// the root.
    fn branch(&self, path: &[Node], out: &mut impl Out) {
        for (i, &n) in path.iter().enumerate() {
            if i > 0 {
                out.put(GROUP_MARK);
            }
            if !text::label(self.text, n, out) {
                out.put('?');
            }
        }
        if path.is_empty() {
            out.str(ROOT_NAME);
        }
    }

    /// The branch on the left, cut from its start when too long so the
    /// deepest segments stay visible, and `status` on the right.
    fn header(&self, screen: &mut impl Screen, target: Target, status: &Status) {
        screen.begin_row(RowMarks {
            header: true,
            ..RowMarks::default()
        });
        let cols = self.cols;
        let len = status.len as u32;
        let room = cols.saturating_sub(len + 1);
        if room == 0 {
            ellipsized(screen, len, cols, |c| c.str(status.as_str()));
        } else {
            // The entries down to `target`, found once.
            let mut nodes = [self.root; MAX_DEPTH + 1];
            let mut depth = 0;
            self.path(target, |n| {
                nodes[depth] = n;
                depth += 1;
            });
            let path = &nodes[..depth];
            let branch = width(|o| self.branch(path, o));
            let left = if branch <= room {
                self.branch(path, &mut Clip::all(screen));
                branch
            } else {
                screen.text("…");
                self.branch(path, &mut Clip::new(screen, branch - (room - 1), room - 1));
                room
            };
            spaces(screen, cols - left - len);
            screen.text(status.as_str());
        }
        screen.end_row();
    }

    // ---- For the walks -------------------------------------------------

    /// The page shown and how many the entry has, in a detail view.
    #[cfg(feature = "walk")]
    pub(crate) fn detail(&self) -> Option<(u32, u32)> {
        self.detail.map(|p| (p, self.pages(self.cursor.node)))
    }

    #[cfg(feature = "walk")]
    pub(crate) fn level(&self) -> usize {
        self.depth
    }

    #[cfg(feature = "walk")]
    pub(crate) fn cursor_index(&self) -> u32 {
        self.cursor.index
    }

    #[cfg(feature = "walk")]
    pub(crate) fn stops_in_level(&self) -> u32 {
        let stops = self
            .rows_from(self.first_row())
            .filter(|&r| self.stops(r))
            .count();
        u32::try_from(stops).unwrap_or(u32::MAX)
    }

    #[cfg(feature = "walk")]
    pub(crate) fn selected_pending(&self) -> bool {
        self.pending(self.cursor)
    }

    #[cfg(feature = "walk")]
    pub(crate) fn selected_expandable(&self) -> bool {
        self.expandable(self.cursor)
    }

    /// Whether #5 now would undo an accepted entry that has an accepted
    /// ancestor or descendant.
    #[cfg(feature = "walk")]
    pub(crate) fn would_undo_nested(&self) -> bool {
        let r = self.cursor;
        self.detail.is_none()
            && self.accepted(r.node)
            && (self.covered_above(r) || self.has_accepted_under(r.node))
    }
}
