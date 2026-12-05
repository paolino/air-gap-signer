//! The streaming decoder's interface: check a transaction, then write its
//! review to a sink. Not built yet: `check` refuses everything.

use core::fmt;
use core::ops::Range;

/// The largest transaction accepted: Cardano mainnet's `maxTxSize`.
pub const MAX_TX_BYTES: usize = 16_384;

/// The longest review a transaction of at most [`MAX_TX_BYTES`] can have,
/// rounded up: the size of the WASM module's output buffer.
pub const REVIEW_MAX: usize = 96 * 1024;

/// Where the review text goes, a piece at a time.
pub trait Sink {
    /// Append `text`, or say there is no room for it.
    fn write(&mut self, text: &str) -> Result<(), Full>;
}

/// A sink had no room for the review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Full;

/// Why a transaction is not reviewed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Longer than [`MAX_TX_BYTES`].
    TooLong,
    /// Nested deeper than [`crate::MAX_NESTING`] levels.
    TooDeep,
    /// Not a Conway transaction the ledger would read as shown.
    Malformed {
        /// What is wrong.
        what: &'static str,
        /// The byte of the input where it was found.
        at: usize,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the transaction is longer than {MAX_TX_BYTES} bytes"),
            Self::TooDeep => write!(
                f,
                "the transaction nests deeper than {} levels",
                crate::MAX_NESTING
            ),
            Self::Malformed { what, at } => {
                write!(f, "not a Cardano transaction: {what} at byte {at}")
            }
        }
    }
}

/// The decoder's fixed working memory.
pub struct Workspace {
    _keys: [u16; MAX_TX_BYTES / 2],
}

impl Workspace {
    /// An empty workspace.
    pub const fn new() -> Self {
        Self {
            _keys: [0; MAX_TX_BYTES / 2],
        }
    }
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

/// A transaction that passed every check, and what writing needs of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// The body's bytes in the input: what is hashed and signed.
    pub body: Range<usize>,
}

/// Check the whole transaction; nothing is written.
pub fn check(_cbor: &[u8], _ws: &mut Workspace) -> Result<Checked, Refusal> {
    Err(Refusal::Malformed {
        what: "the streaming decoder is not built yet",
        at: 0,
    })
}

/// Write the review of a checked transaction, with its transaction id
/// last when given.
pub fn write(
    _cbor: &[u8],
    _checked: &Checked,
    _ws: &mut Workspace,
    _sink: &mut impl Sink,
    _tx_id: Option<&[u8; 32]>,
) -> Result<(), Full> {
    Ok(())
}

#[cfg(feature = "std")]
impl Sink for std::string::String {
    fn write(&mut self, text: &str) -> Result<(), Full> {
        self.push_str(text);
        Ok(())
    }
}
