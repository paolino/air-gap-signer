//! The streaming decoder's interface: check a transaction, then write its
//! review to a sink. The design: `docs/dev/streaming-decoder.md`.

use crate::cbor::{Frame, NO_FRAME};
use crate::MAX_NESTING;
use core::fmt;
use core::ops::Range;

/// The largest transaction accepted: Cardano mainnet's `maxTxSize`.
pub const MAX_TX_BYTES: usize = 16_384;

/// The longest review a transaction of at most [`MAX_TX_BYTES`] can have,
/// rounded up: the size of the WASM module's output buffer. A construct's
/// text is at most 16/3 of its bytes (a one-byte name `"` minted at -24:
/// 3 bytes give `"\" (22)":"-24",`, 16 characters).
pub const REVIEW_MAX: usize = 96 * 1024;

/// Entries of the key table: every entry stands for at least two bytes of
/// input, so a transaction of [`MAX_TX_BYTES`] never fills it.
pub(crate) const KEYS: usize = MAX_TX_BYTES / 2;

/// Entries of the digest table: a structured item of a checked set or map
/// (an input, a certificate, a proposal, a credential, a voter, an action
/// id) is at least 32 bytes, so one set of a transaction of
/// [`MAX_TX_BYTES`] has at most this many.
pub(crate) const DIGESTS: usize = MAX_TX_BYTES / 32;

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
    /// Nested deeper than [`MAX_NESTING`] levels.
    TooDeep,
    /// The review is longer than the sink can hold: [`REVIEW_MAX`] bytes
    /// for the WASM module, which no transaction within the size limit
    /// reaches.
    ReviewTooLong,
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
            Self::TooDeep => write!(f, "the transaction nests deeper than {MAX_NESTING} levels"),
            Self::ReviewTooLong => write!(f, "the review is longer than {REVIEW_MAX} bytes"),
            Self::Malformed { what, at } => {
                write!(f, "not a Cardano transaction: {what} at byte {at}")
            }
        }
    }
}

/// The decoder's fixed working memory: the key table (16,384 bytes), the
/// digest table (512 entries of 18 bytes) and the frames of the walks over
/// nested data (256 of 8 bytes). The same whatever the transaction holds.
pub struct Workspace {
    pub(crate) keys: [u16; KEYS],
    pub(crate) top: usize,
    pub(crate) digests: [([u8; 16], u16); DIGESTS],
    pub(crate) frames: [Frame; MAX_NESTING],
}

impl Workspace {
    /// An empty workspace.
    pub const fn new() -> Self {
        Self {
            keys: [0; KEYS],
            top: 0,
            digests: [([0; 16], 0); DIGESTS],
            frames: [NO_FRAME; MAX_NESTING],
        }
    }
}

// The workspace is the decoder's whole memory besides the stack: the key
// table, the digest table and the frames, nothing that grows.
const _: () = {
    assert!(core::mem::size_of::<Frame>() == 8);
    assert!(
        core::mem::size_of::<Workspace>()
            <= 2 * KEYS + 18 * DIGESTS + 8 * MAX_NESTING + core::mem::size_of::<usize>()
    );
};

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

/// The network the outputs pay to, for the validity dates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Network {
    Mainnet,
    Testnet,
}

/// A transaction that passed every check, and what writing needs of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    /// The body's bytes in the input: what is hashed and signed.
    pub body: Range<usize>,
    /// Where each body field's value starts, by key.
    pub(crate) fields: [Option<u16>; 23],
    /// Mainnet when some output pays to a Shelley address and every such
    /// output pays to mainnet; testnet when some pays to a testnet.
    pub(crate) network: Option<Network>,
}

/// Check the whole transaction: its size, its nesting, then everything
/// the ledger reads. Nothing is written.
pub fn check(cbor: &[u8], ws: &mut Workspace) -> Result<Checked, Refusal> {
    check_size(cbor.len())?;
    if crate::nesting::exceeds::<MAX_NESTING>(cbor) {
        return Err(Refusal::TooDeep);
    }
    crate::grammar::check(cbor, ws)
}

/// Refuse a transaction of `len` bytes over [`MAX_TX_BYTES`], before
/// receiving it.
pub fn check_size(len: usize) -> Result<(), Refusal> {
    if len > MAX_TX_BYTES {
        return Err(Refusal::TooLong);
    }
    Ok(())
}

/// Write the review of a checked transaction, with its transaction id
/// last when given. Only a full sink stops it.
pub fn write(
    cbor: &[u8],
    checked: &Checked,
    ws: &mut Workspace,
    sink: &mut impl Sink,
    tx_id: Option<&[u8; 32]>,
) -> Result<(), Full> {
    crate::emit::write(cbor, checked, ws, sink, tx_id)
}

#[cfg(feature = "std")]
impl Sink for std::string::String {
    fn write(&mut self, text: &str) -> Result<(), Full> {
        self.push_str(text);
        Ok(())
    }
}
