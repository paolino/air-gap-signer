//! How deeply a transaction's CBOR nests, measured before decoding.
//!
//! Counting: a leaf (integer, byte or text string, simple value, float)
//! is level 0; an array, a map or a tag is one level above the deepest
//! item it holds (for a map, keys and values alike). A byte string right
//! after a tag may hold embedded CBOR: its content is counted as the item
//! inside the tag, so `[24(<<[0]>>)]` reaches level 3. Any tag, not only
//! 24: pallas reads an inline datum or a reference script's bytes as CBOR
//! whatever tag wraps them (`CborWrap`). A big integer's bytes (tags 2
//! and 3) count only when they happen to be well-formed CBOR. The walk
//! uses no recursion and no allocation: one frame per open level, at most
//! `LIMIT` of them.
//!
//! What is not well-formed CBOR is left to the decoder to refuse, except
//! that the depth already reached still counts. Embedded bytes that are
//! not one well-formed item are skipped, and the walk goes on after them.

/// An open array, map or embedded CBOR string: 12 bytes on a 32-bit
/// target, so the walk's stack stays small next to the decoder's.
#[derive(Clone, Copy)]
struct Frame {
    /// Items still expected, saturated at `u32::MAX` (the input ends long
    /// before); unused for an indefinite length.
    remaining: u32,
    /// Where this frame's innermost embedded string ends.
    end: usize,
    /// The level of this frame's own array, map or tag.
    level: u16,
    /// Open until its break byte.
    indefinite: bool,
    embedded: bool,
}

const CLOSED: Frame = Frame {
    remaining: 0,
    end: 0,
    level: 0,
    indefinite: false,
    embedded: false,
};

/// What the walk found before the end of the input.
enum Stop {
    /// The input is not well-formed CBOR at this point.
    Malformed,
    /// Some item is deeper than the limit.
    TooDeep,
}

/// Whether some item of `cbor` nests deeper than `LIMIT` levels.
pub(crate) fn exceeds<const LIMIT: usize>(cbor: &[u8]) -> bool {
    const { assert!(LIMIT <= u16::MAX as usize) };
    // Borrowed by the walk rather than moved into it: one copy on the stack.
    let mut frames = [CLOSED; LIMIT];
    let mut walk = Walk {
        cbor,
        pos: 0,
        frames: &mut frames,
        open: 0,
    };
    loop {
        match walk.item() {
            Ok(true) => continue,
            Ok(false) => return false,
            Err(Stop::TooDeep) => return true,
            Err(Stop::Malformed) => {
                if !walk.abandon_embedded() {
                    return false;
                }
            }
        }
    }
}

struct Walk<'a> {
    cbor: &'a [u8],
    pos: usize,
    /// One per level that can be open; its length is the limit.
    frames: &'a mut [Frame],
    open: usize,
}

impl Walk<'_> {
    fn limit(&self) -> usize {
        self.frames.len()
    }

    fn top(&self) -> Option<&Frame> {
        self.open.checked_sub(1).map(|i| &self.frames[i])
    }

    fn level(&self) -> usize {
        self.top().map_or(0, |f| usize::from(f.level))
    }

    /// Reading stops at the end of the innermost embedded string.
    fn end(&self) -> usize {
        self.top().map_or(self.cbor.len(), |f| f.end)
    }

    fn byte(&mut self) -> Result<u8, Stop> {
        if self.pos >= self.end() {
            return Err(Stop::Malformed);
        }
        self.pos += 1;
        Ok(self.cbor[self.pos - 1])
    }

    fn skip(&mut self, n: u64) -> Result<(), Stop> {
        let left = (self.end() - self.pos) as u64;
        if n > left {
            return Err(Stop::Malformed);
        }
        self.pos += n as usize;
        Ok(())
    }

    /// The argument of a header; `None` for an indefinite length.
    fn argument(&mut self, info: u8) -> Result<Option<u64>, Stop> {
        let size = match info {
            0..=23 => return Ok(Some(u64::from(info))),
            24 => 1,
            25 => 2,
            26 => 4,
            27 => 8,
            31 => return Ok(None),
            _ => return Err(Stop::Malformed),
        };
        let mut value = 0u64;
        for _ in 0..size {
            value = value << 8 | u64::from(self.byte()?);
        }
        Ok(Some(value))
    }

    /// Open a frame at `level`, unless that is deeper than the limit.
    fn push(&mut self, level: usize, frame: Frame) -> Result<(), Stop> {
        if level > self.limit() || self.open == self.limit() {
            return Err(Stop::TooDeep);
        }
        self.frames[self.open] = Frame {
            level: level as u16,
            ..frame
        };
        self.open += 1;
        Ok(())
    }

    /// Walk one data item, with the tags in front of it. `Ok(false)` once
    /// the outermost item is complete.
    fn item(&mut self) -> Result<bool, Stop> {
        let mut tags = 0;
        let (major, argument) = loop {
            let initial = self.byte()?;
            let (major, info) = (initial >> 5, initial & 0x1f);
            if initial == 0xff {
                return match self.top() {
                    Some(f) if f.indefinite && tags == 0 => {
                        self.open -= 1;
                        self.completed()
                    }
                    _ => Err(Stop::Malformed),
                };
            }
            let argument = self.argument(info)?;
            if major != 6 {
                break (major, argument);
            }
            if argument.is_none() {
                return Err(Stop::Malformed);
            }
            tags += 1;
            if self.level() + tags > self.limit() {
                return Err(Stop::TooDeep);
            }
        };
        let level = self.level() + tags;
        match (major, argument) {
            (0 | 1 | 7, Some(_)) => {}
            (2, Some(n)) if tags > 0 => {
                self.skip(n)?;
                let end = self.pos;
                self.pos -= n as usize;
                let frame = Frame {
                    remaining: 1,
                    end,
                    embedded: true,
                    ..CLOSED
                };
                return self.push(level, frame).map(|()| true);
            }
            (2 | 3, Some(n)) => self.skip(n)?,
            (2 | 3, None) => loop {
                let initial = self.byte()?;
                if initial == 0xff {
                    break;
                }
                if initial >> 5 != major {
                    return Err(Stop::Malformed);
                }
                match self.argument(initial & 0x1f)? {
                    Some(n) => self.skip(n)?,
                    None => return Err(Stop::Malformed),
                }
            },
            (4 | 5, count) => {
                let pairs = u64::from(major == 5) + 1;
                let remaining = count.map(|n| n.saturating_mul(pairs));
                let frame = Frame {
                    remaining: remaining.map_or(0, |n| n.min(u64::from(u32::MAX)) as u32),
                    end: self.end(),
                    indefinite: remaining.is_none(),
                    ..CLOSED
                };
                self.push(level + 1, frame)?;
                if remaining != Some(0) {
                    return Ok(true);
                }
                self.open -= 1;
            }
            _ => return Err(Stop::Malformed),
        }
        self.completed()
    }

    /// One item ended: close every frame it completes.
    fn completed(&mut self) -> Result<bool, Stop> {
        while let Some(i) = self.open.checked_sub(1) {
            let frame = &mut self.frames[i];
            if frame.indefinite {
                return Ok(true);
            }
            frame.remaining -= 1;
            if frame.remaining > 0 {
                return Ok(true);
            }
            if frame.embedded {
                // Bytes after the embedded item are not decoded.
                self.pos = frame.end;
            }
            self.open -= 1;
        }
        Ok(false)
    }

    /// Give up on the innermost embedded string and go on after it, as
    /// one complete item. False when there is none to give up on.
    fn abandon_embedded(&mut self) -> bool {
        let Some(i) = self.frames[..self.open].iter().rposition(|f| f.embedded) else {
            return false;
        };
        self.pos = self.frames[i].end;
        self.open = i + 1;
        self.frames[i].remaining = 1;
        matches!(self.completed(), Ok(true))
    }
}

#[cfg(test)]
mod tests {
    use super::exceeds;
    use alloc::vec;
    use alloc::vec::Vec;

    /// The deepest level `cbor` reaches, found as the smallest limit it
    /// does not exceed.
    fn depth(cbor: &[u8]) -> usize {
        macro_rules! first_within {
            ($($n:literal)*) => {$(
                if !exceeds::<$n>(cbor) { return $n; }
            )*};
        }
        first_within!(0 1 2 3 4 5 6 7 8 9 10 11 12);
        panic!("deeper than 12");
    }

    fn lists(n: usize, inner: &[u8]) -> Vec<u8> {
        let mut out = vec![0x81; n];
        out.extend_from_slice(inner);
        out
    }

    /// `bytes` wrapped as a tag-24 byte string (embedded CBOR).
    fn embedded(bytes: &[u8]) -> Vec<u8> {
        assert!(bytes.len() < 24);
        let mut out = vec![0xd8, 24, 0x40 | bytes.len() as u8];
        out.extend_from_slice(bytes);
        out
    }

    #[test]
    fn a_leaf_is_level_zero() {
        assert_eq!(depth(&[0x00]), 0); // 0
        assert_eq!(depth(&[0x43, 1, 2, 3]), 0); // h'010203'
        assert_eq!(depth(&[0x62, b'h', b'i']), 0); // "hi"
        assert_eq!(depth(&[0xf6]), 0); // null
        assert_eq!(depth(&[0x1b, 0, 0, 0, 0, 0, 0, 0, 1]), 0); // 8-byte integer
    }

    #[test]
    fn each_array_map_and_tag_is_one_level() {
        assert_eq!(depth(&[0x80]), 1); // []
        assert_eq!(depth(&[0xa0]), 1); // {}
        assert_eq!(depth(&[0x81, 0x00]), 1); // [0]
        assert_eq!(depth(&lists(5, &[0x00])), 5);
        assert_eq!(depth(&[0xa1, 0x00, 0x81, 0x00]), 2); // {0: [0]}
        assert_eq!(depth(&[0xa1, 0x81, 0x00, 0x00]), 2); // {[0]: 0}: keys count
                                                         // Tag 2, a big integer: the tag.
        assert_eq!(depth(&[0xc2, 0x41, 0x01]), 1);
        // A Plutus constructor, 121([0]): the tag and the list.
        assert_eq!(depth(&[0xd8, 121, 0x81, 0x00]), 2);
        // Two tags on one item: two levels.
        assert_eq!(depth(&[0xc1, 0xc1, 0x00]), 2);
    }

    #[test]
    fn the_deepest_path_counts_not_the_sum() {
        // [[0], [[0]], 0]
        assert_eq!(depth(&[0x83, 0x81, 0x00, 0x81, 0x81, 0x00, 0x00]), 3);
        // [0, 0, [[[0]]]]
        assert_eq!(depth(&[0x83, 0x00, 0x00, 0x81, 0x81, 0x81, 0x00]), 4);
    }

    #[test]
    fn indefinite_lengths_nest_like_definite_ones() {
        // [_ [_ 0], 0]
        assert_eq!(depth(&[0x9f, 0x9f, 0x00, 0xff, 0x00, 0xff]), 2);
        // {_ 0: [_ ]}
        assert_eq!(depth(&[0xbf, 0x00, 0x9f, 0xff, 0xff]), 2);
        // (_ h'01', h'02') is one byte string, a leaf
        assert_eq!(depth(&[0x5f, 0x41, 1, 0x41, 2, 0xff]), 0);
    }

    #[test]
    fn embedded_cbor_continues_the_count() {
        // [24(<<[[0]]>>)]: list, tag, then the two embedded lists.
        let mut tx = vec![0x81];
        tx.extend(embedded(&lists(2, &[0x00])));
        assert_eq!(depth(&tx), 4);
        // Embedded inside embedded.
        let inner = embedded(&[0x81, 0x00]);
        assert_eq!(depth(&embedded(&inner)), 3);
        // The decoder reads embedded CBOR under any tag, not only 24:
        // 25(<<[0]>>), 0(<<[0]>>), 2(<<[0]>>), 1000(<<[0]>>).
        assert_eq!(depth(&[0xd8, 25, 0x42, 0x81, 0x00]), 2);
        assert_eq!(depth(&[0xc0, 0x42, 0x81, 0x00]), 2);
        assert_eq!(depth(&[0xc2, 0x42, 0x81, 0x00]), 2);
        assert_eq!(depth(&[0xd9, 0x03, 0xe8, 0x42, 0x81, 0x00]), 2);
        // Only the byte string right after a tag: 1(2(<<[0]>>)) opens it,
        // [h'810100'] does not.
        assert_eq!(depth(&[0xc1, 0xc2, 0x42, 0x81, 0x00]), 3);
        assert_eq!(depth(&[0x81, 0x43, 0x81, 0x81, 0x00]), 1);
    }

    #[test]
    fn big_integers_that_are_not_cbor_stay_leaves() {
        // 2(h'ff'): not an item; 2(h'0102'): 1 then a trailing byte;
        // 3(h'1c'): an integer header without its bytes.
        assert_eq!(depth(&[0xc2, 0x41, 0xff]), 1);
        assert_eq!(depth(&[0xc2, 0x42, 0x01, 0x02]), 1);
        assert_eq!(depth(&[0xc3, 0x41, 0x1c]), 1);
        // A 64-byte magnitude of 0xff bytes, inside 8 lists.
        let mut big = vec![0x81; 8];
        big.extend([0xc2, 0x58, 64]);
        big.extend([0xff; 64]);
        assert_eq!(depth(&big), 9);
    }

    #[test]
    fn items_after_embedded_cbor_are_still_counted() {
        // [24(<<0>>), [[[0]]]]
        let mut tx = vec![0x82];
        tx.extend(embedded(&[0x00]));
        tx.extend(lists(3, &[0x00]));
        assert_eq!(depth(&tx), 4);
    }

    #[test]
    fn embedded_bytes_that_are_not_cbor_do_not_end_the_count() {
        // [24(h'ff'), [[[0]]]]: 0xff alone is not an item.
        let mut tx = vec![0x82];
        tx.extend(embedded(&[0xff]));
        tx.extend(lists(3, &[0x00]));
        assert_eq!(depth(&tx), 4);
        // [24(<<[[ ... truncated>>), [[[0]]]]
        let mut tx = vec![0x82];
        tx.extend(embedded(&[0x82, 0x82, 0x00]));
        tx.extend(lists(3, &[0x00]));
        assert_eq!(depth(&tx), 4);
        // Trailing bytes inside the embedded string are skipped.
        let mut tx = vec![0x82];
        tx.extend(embedded(&[0x00, 0x81, 0x81, 0x81, 0x81, 0x00]));
        tx.extend(lists(3, &[0x00]));
        assert_eq!(depth(&tx), 4);
    }

    #[test]
    fn nesting_is_refused_even_when_the_rest_is_malformed() {
        // Ten lists, then the input ends.
        assert!(exceeds::<9>(&[0x81; 10]));
        assert!(!exceeds::<10>(&[0x81; 10]));
        // Ten tags, then the input ends.
        assert!(exceeds::<9>(&[0xc1; 10]));
    }

    #[test]
    fn huge_declared_lengths_are_not_trusted() {
        // An array claiming 2^64 - 1 items, holding one: no panic, no hang.
        let mut cbor = vec![0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
        cbor.extend(lists(3, &[0x00]));
        assert!(exceeds::<3>(&cbor));
        // A map claiming 2^63 pairs: twice that overflows.
        let cbor = [0xbb, 0x80, 0, 0, 0, 0, 0, 0, 0, 0x81, 0x81, 0x00];
        assert!(exceeds::<2>(&cbor));
        assert!(!exceeds::<3>(&cbor));
        // A byte string claiming more than the input holds.
        assert!(!exceeds::<0>(&[0x5b, 0xff, 0, 0, 0, 0, 0, 0, 0, 1]));
    }

    #[test]
    fn one_open_level_costs_at_most_16_bytes_of_stack() {
        // 12 on the 32-bit board; the walk keeps MAX_NESTING of them.
        assert!(core::mem::size_of::<super::Frame>() <= 16);
    }

    #[test]
    fn empty_and_cut_input_is_not_refused_for_depth() {
        assert!(!exceeds::<0>(&[]));
        assert!(!exceeds::<0>(&[0x18])); // integer with its byte missing
        assert!(!exceeds::<0>(&[0xff])); // a break outside any container
    }
}
