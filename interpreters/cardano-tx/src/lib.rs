//! Interpreter for Cardano transactions: checks the transaction CBOR on
//! the USB stick and writes the review the signer shows, as JSON text.
//!
//! A streaming decoder: it builds no decoded transaction and no review in
//! memory. It checks the whole transaction first ([`check`]), then writes
//! the review a piece at a time to a [`Sink`] ([`write`]); its memory is a
//! fixed [`Workspace`] and the stack, bounded by the nesting limit, not by
//! anything the transaction counts. Without the default `std` feature it
//! needs no allocator, so the same decoder runs in microcontroller
//! firmware. The design: `docs/dev/streaming-decoder.md`.
//!
//! As a WASM module it has the ABI of `echo-hex`: `alloc` and
//! `interpret`, with `interpret_error`, and no imports.

#![cfg_attr(not(feature = "std"), no_std)]

mod cbor;
mod emit;
mod grammar;
mod nesting;
#[cfg(feature = "count-sort")]
pub mod sort;
#[cfg(not(feature = "count-sort"))]
mod sort;
mod stream;
mod text;

pub use stream::{
    check, check_size, write, Checked, Full, Refusal, Sink, Workspace, MAX_TX_BYTES, REVIEW_MAX,
};

/// The deepest a transaction's CBOR may nest. Every signer refuses a
/// deeper one before reading it further, with the same reason. 256 is
/// eight times the deepest of 46,434 mainnet transactions surveyed in
/// `docs/dev/stm32-decoder-footprint.md`, section Nesting.
pub const MAX_NESTING: usize = 256;

/// Refuse a transaction that nests deeper than [`MAX_NESTING`] levels.
/// [`check`] does this before anything else.
///
/// The count covers the whole transaction: a leaf (integer, byte or text
/// string, simple value, float) is level 0; an array, a map or a tag is
/// one level above the deepest item it holds, map keys included; the
/// content of a byte string right after a tag, when it is well-formed
/// CBOR, is the item inside that tag. A Plutus constructor `121([...])` is
/// two levels. Input that is not well-formed CBOR is left to the grammar
/// to refuse, but the depth it reaches still counts.
pub fn check_nesting(cbor: &[u8]) -> Result<(), Refusal> {
    if nesting::exceeds::<MAX_NESTING>(cbor) {
        return Err(Refusal::TooDeep);
    }
    Ok(())
}

#[cfg(feature = "std")]
mod with_std {
    use super::{check, write, Refusal, Workspace};
    use std::ops::Range;

    fn checked(cbor: &[u8]) -> Result<(Box<Workspace>, super::Checked), Refusal> {
        let mut ws = Box::new(Workspace::new());
        let checked = check(cbor, &mut ws)?;
        Ok((ws, checked))
    }

    /// The review of a transaction, as JSON text, or why it is refused.
    pub fn describe(cbor: &[u8]) -> Result<String, String> {
        let (mut ws, checked) = checked(cbor).map_err(|r| r.to_string())?;
        let mut text = String::new();
        write(cbor, &checked, &mut ws, &mut text, None).map_err(|_| "unreachable".to_string())?;
        Ok(text)
    }

    /// The body's bytes in the transaction: what is hashed and signed.
    pub fn body_range(cbor: &[u8]) -> Result<Range<usize>, String> {
        Ok(checked(cbor).map_err(|r| r.to_string())?.1.body)
    }

    /// The review with the transaction id last, the body's byte range and
    /// the id: blake2b-256 of the body bytes.
    pub fn conway_preview(
        cbor: &[u8],
    ) -> Result<(serde_json::Value, Range<usize>, [u8; 32]), String> {
        use blake2::digest::consts::U32;
        use blake2::{Blake2b, Digest};
        let (mut ws, checked) = checked(cbor).map_err(|r| r.to_string())?;
        let digest: [u8; 32] = Blake2b::<U32>::digest(&cbor[checked.body.clone()]).into();
        let mut text = String::new();
        write(cbor, &checked, &mut ws, &mut text, Some(&digest))
            .map_err(|_| "unreachable".to_string())?;
        let fields = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        Ok((fields, checked.body, digest))
    }

    /// Lovelace as ADA with all six decimals: `1.500000 ADA`.
    pub fn ada(lovelace: u64) -> String {
        format!("{}.{:06} ADA", lovelace / 1_000_000, lovelace % 1_000_000)
    }
}

#[cfg(feature = "std")]
pub use with_std::{ada, body_range, conway_preview, describe};

/// The interpreter ABI the signer's sandbox calls.
#[cfg(target_arch = "wasm32")]
mod abi {
    use crate::{check, check_size, write, Full, Sink, Workspace, REVIEW_MAX};
    use core::fmt::Write as _;
    use core::ptr::addr_of_mut;

    /// Reserve `size` bytes of linear memory for the host to write the
    /// transaction into, whatever the size: `interpret` refuses one over
    /// the size limit with its reason.
    #[no_mangle]
    pub extern "C" fn alloc(size: i32) -> i32 {
        let mut buf = Vec::<u8>::with_capacity(size.max(0) as usize);
        let ptr = buf.as_mut_ptr();
        core::mem::forget(buf);
        ptr as i32
    }

    /// The sandbox reads at most this many bytes of a refusal reason
    /// (`signer_core::wasm_sandbox::REFUSAL_REASON_MAX`).
    const REASON_MAX: usize = 1024;

    /// A length-prefixed buffer the host reads: 4 bytes of length (little
    /// endian), then the text.
    struct Prefixed<const N: usize> {
        bytes: [u8; N],
        len: usize,
    }

    impl<const N: usize> Sink for Prefixed<N> {
        fn write(&mut self, text: &str) -> Result<(), Full> {
            let end = self.len + text.len();
            self.bytes
                .get_mut(4 + self.len..4 + end)
                .ok_or(Full)?
                .copy_from_slice(text.as_bytes());
            self.len = end;
            Ok(())
        }
    }

    impl<const N: usize> core::fmt::Write for Prefixed<N> {
        /// A refusal reason: a fixed text and a byte position, far shorter
        /// than the buffer.
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            Sink::write(self, s).map_err(|Full| core::fmt::Error)
        }
    }

    impl<const N: usize> Prefixed<N> {
        fn finish(&mut self) -> i32 {
            self.bytes[..4].copy_from_slice(&(self.len as u32).to_le_bytes());
            self.bytes.as_ptr() as i32
        }
    }

    static mut REVIEW: Prefixed<{ 4 + REVIEW_MAX }> = Prefixed {
        bytes: [0; 4 + REVIEW_MAX],
        len: 0,
    };
    static mut REFUSAL: Prefixed<{ 4 + REASON_MAX }> = Prefixed {
        bytes: [0; 4 + REASON_MAX],
        len: 0,
    };
    static mut WORKSPACE: Workspace = Workspace::new();
    static mut REFUSED: bool = false;

    /// Check the transaction at `ptr..ptr+len` and return a pointer to its
    /// review JSON, prefixed by its length as a little-endian u32.
    /// Anything that is not a transaction returns 0, which the sandbox
    /// reports as a refusal with the reason from `interpret_error`: an
    /// error never reaches the review.
    #[no_mangle]
    pub extern "C" fn interpret(ptr: i32, len: i32) -> i32 {
        // The module runs one call at a time, in one thread: the statics
        // are used by this call alone.
        let (review, refusal, ws, refused) = unsafe {
            (
                &mut *addr_of_mut!(REVIEW),
                &mut *addr_of_mut!(REFUSAL),
                &mut *addr_of_mut!(WORKSPACE),
                &mut *addr_of_mut!(REFUSED),
            )
        };
        review.len = 0;
        refusal.len = 0;
        let len = len.max(0) as usize;
        let outcome = check_size(len).and_then(|()| {
            let cbor = unsafe { core::slice::from_raw_parts(ptr as *const u8, len) };
            let checked = check(cbor, ws)?;
            write(cbor, &checked, ws, review, None)
                .map_err(|Full| crate::Refusal::ReviewTooLong)?;
            Ok(())
        });
        *refused = outcome.is_err();
        match outcome {
            Ok(()) => review.finish(),
            Err(reason) => {
                let _ = write!(refusal, "{reason}");
                0
            }
        }
    }

    /// The reason `interpret` last returned 0, prefixed by its length as a
    /// little-endian u32; 0 before any refusal.
    #[no_mangle]
    pub extern "C" fn interpret_error() -> i32 {
        let (refusal, refused) = unsafe { (&mut *addr_of_mut!(REFUSAL), *addr_of_mut!(REFUSED)) };
        if refused {
            refusal.finish()
        } else {
            0
        }
    }
}
