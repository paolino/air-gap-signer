//! The transaction review on the Pi: the model shared with the STM32
//! controller (`review-model`), and the screen the Pi's displays draw.

pub use review_model::{
    state_bytes, ButtonEvent, Outcome, Review, ReviewError, UnreadPage, GROUP_MARK, MIN_COLS,
    MIN_ROWS,
};
use review_model::{RowMarks, Screen, ScreenKind};

/// One entry of the level shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub text: String,
    pub selected: bool,
    /// Something here, or under it, still has to be shown before Confirm
    /// counts; drawn in its own colour.
    pub pending: bool,
    /// Accepted without being read (here or in a branch above); drawn
    /// apart from what was actually seen.
    pub waived: bool,
}

/// What the display must draw now: a header row, then the body.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    /// The entries of one level of the tree.
    Overview { header: String, rows: Vec<Row> },
    /// One value in full, a page at a time.
    Detail { header: String, rows: Vec<String> },
}

/// Entry bits for a review of `text`.
pub fn bits_for(text: &str) -> Vec<u8> {
    vec![0; state_bytes(text.len())]
}

/// The screen the review shows now.
pub fn view(review: &Review) -> View {
    let mut build = Build::default();
    review.view(&mut build);
    build.view()
}

/// A page of the guided reading.
pub fn unread_view(review: &Review, page: &UnreadPage) -> View {
    let mut build = Build::default();
    review.unread_view(page, &mut build);
    build.view()
}

/// Collects a screen the model writes into a [`View`].
#[derive(Default)]
struct Build {
    kind: Option<ScreenKind>,
    header: String,
    rows: Vec<Row>,
    row: Option<(String, RowMarks)>,
}

impl Screen for Build {
    fn begin(&mut self, kind: ScreenKind) {
        self.kind = Some(kind);
    }
    fn begin_row(&mut self, marks: RowMarks) {
        self.row = Some((String::new(), marks));
    }
    fn text(&mut self, piece: &str) {
        if let Some((text, _)) = &mut self.row {
            text.push_str(piece);
        }
    }
    fn end_row(&mut self) {
        let Some((text, marks)) = self.row.take() else {
            return;
        };
        if marks.header {
            self.header = text;
        } else {
            self.rows.push(Row {
                text,
                selected: marks.selected,
                pending: marks.pending,
                waived: marks.waived,
            });
        }
    }
}

impl Build {
    fn view(self) -> View {
        match self.kind {
            Some(ScreenKind::Detail) => View::Detail {
                header: self.header,
                rows: self.rows.into_iter().map(|r| r.text).collect(),
            },
            _ => View::Overview {
                header: self.header,
                rows: self.rows,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pi_draws_the_screens_the_model_writes() {
        let text = r#"{"fee":"1","outputs":[{"address":"addr1"}]}"#;
        let mut bits = bits_for(text);
        let mut review = Review::new(text, 22, 11, &mut bits).unwrap();
        let View::Overview { header, rows } = view(&review) else {
            panic!("a level first");
        };
        assert_eq!(header, "REVIEW          1 left");
        let texts: Vec<_> = rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["fee: 1", "outputs", "  _0"]);
        assert!(rows[0].selected && rows[2].pending && !rows[2].waived);
        review.handle(ButtonEvent::Open);
        let View::Detail { header, rows } = view(&review) else {
            panic!("the fee in full");
        };
        assert_eq!(header, "fee                1/1");
        assert_eq!(rows, ["fee:", " 1"]);
    }
}
