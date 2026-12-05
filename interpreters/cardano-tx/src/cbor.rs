//! Reading CBOR in place: item headers, arrays and maps item by item, a
//! walk over any well-formed item with an explicit stack, and an order on
//! decoded values. Nothing here knows about Cardano or allocates.

use crate::stream::Refusal;
use core::cmp::Ordering;
use core::ops::Range;

pub(crate) type Res<T> = Result<T, Refusal>;

pub(crate) fn bad(what: &'static str, at: usize) -> Refusal {
    Refusal::Malformed { what, at }
}

pub(crate) const ENDS_EARLY: &str = "the input ends inside an item";
pub(crate) const NOT_WELL_FORMED: &str = "an item is not well-formed CBOR";
pub(crate) const WRONG_TYPE: &str = "an item has the wrong type";
pub(crate) const WRONG_COUNT: &str = "an array has the wrong number of items";
pub(crate) const TOO_DEEP: &str = "an item nests deeper than the decoder walks";

/// One item's header.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Head {
    pub major: u8,
    /// The argument: a value, a length or a count; 0 when indefinite.
    pub arg: u64,
    pub indefinite: bool,
    /// Where the item's content starts.
    pub next: usize,
}

/// The header at `at`.
pub(crate) fn head(b: &[u8], at: usize) -> Res<Head> {
    let first = *b.get(at).ok_or(bad(ENDS_EARLY, at))?;
    let (major, info) = (first >> 5, first & 31);
    let size = match info {
        0..=23 => {
            return Ok(Head {
                major,
                arg: u64::from(info),
                indefinite: false,
                next: at + 1,
            })
        }
        24 => 1,
        25 => 2,
        26 => 4,
        27 => 8,
        31 if matches!(major, 2..=5 | 7) => {
            return Ok(Head {
                major,
                arg: 0,
                indefinite: true,
                next: at + 1,
            })
        }
        _ => return Err(bad(NOT_WELL_FORMED, at)),
    };
    let bytes = b.get(at + 1..at + 1 + size).ok_or(bad(ENDS_EARLY, at))?;
    let arg = bytes.iter().fold(0u64, |v, &x| v << 8 | u64::from(x));
    if major == 7 && size == 1 && arg < 32 {
        return Err(bad(NOT_WELL_FORMED, at));
    }
    Ok(Head {
        major,
        arg,
        indefinite: false,
        next: at + 1 + size,
    })
}

/// `n` bytes from `start`, within the input.
pub(crate) fn span(b: &[u8], start: usize, n: u64, at: usize) -> Res<Range<usize>> {
    let end = usize::try_from(n)
        .ok()
        .and_then(|n| start.checked_add(n))
        .filter(|&e| e <= b.len())
        .ok_or(bad(ENDS_EARLY, at))?;
    Ok(start..end)
}

/// The items of an array, or the keys of a map, one at a time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seq {
    left: u64,
    indefinite: bool,
    count: u64,
}

pub(crate) enum Next {
    /// Another item starts here.
    Item(usize),
    /// No more: the array or map ends before this position.
    Done(usize),
}

impl Seq {
    pub(crate) fn next(&mut self, b: &[u8], at: usize) -> Res<Next> {
        if self.indefinite {
            match b.get(at) {
                None => Err(bad(ENDS_EARLY, at)),
                Some(0xff) => Ok(Next::Done(at + 1)),
                Some(_) => {
                    self.count += 1;
                    Ok(Next::Item(at))
                }
            }
        } else if self.left == 0 {
            Ok(Next::Done(at))
        } else {
            self.left -= 1;
            self.count += 1;
            Ok(Next::Item(at))
        }
    }

    /// The next item, which must be there.
    pub(crate) fn item(&mut self, b: &[u8], at: usize) -> Res<usize> {
        match self.next(b, at)? {
            Next::Item(a) => Ok(a),
            Next::Done(_) => Err(bad(WRONG_COUNT, at)),
        }
    }

    /// The end, which must come now.
    pub(crate) fn end(&mut self, b: &[u8], at: usize) -> Res<usize> {
        match self.next(b, at)? {
            Next::Done(a) => Ok(a),
            Next::Item(_) => Err(bad(WRONG_COUNT, at)),
        }
    }

    /// Items still to come, or `None` for an indefinite length.
    pub(crate) fn remaining(&self) -> Option<u64> {
        (!self.indefinite).then_some(self.left)
    }

    /// Items (or keys) seen so far.
    pub(crate) fn count(&self) -> u64 {
        self.count
    }
}

fn open(b: &[u8], at: usize, major: u8) -> Res<(Seq, usize)> {
    let h = head(b, at)?;
    if h.major != major {
        return Err(bad(WRONG_TYPE, at));
    }
    // Every item takes at least a byte: a longer count cannot be true.
    if h.arg > b.len() as u64 {
        return Err(bad(ENDS_EARLY, at));
    }
    Ok((
        Seq {
            left: h.arg,
            indefinite: h.indefinite,
            count: 0,
        },
        h.next,
    ))
}

pub(crate) fn array(b: &[u8], at: usize) -> Res<(Seq, usize)> {
    open(b, at, 4)
}

pub(crate) fn map(b: &[u8], at: usize) -> Res<(Seq, usize)> {
    open(b, at, 5)
}

pub(crate) fn uint(b: &[u8], at: usize) -> Res<(u64, usize)> {
    let h = head(b, at)?;
    if h.major != 0 {
        return Err(bad(WRONG_TYPE, at));
    }
    Ok((h.arg, h.next))
}

pub(crate) fn int(b: &[u8], at: usize) -> Res<(i128, usize)> {
    let h = head(b, at)?;
    match h.major {
        0 => Ok((i128::from(h.arg), h.next)),
        1 => Ok((-1 - i128::from(h.arg), h.next)),
        _ => Err(bad(WRONG_TYPE, at)),
    }
}

fn string(b: &[u8], at: usize, major: u8) -> Res<(Range<usize>, usize)> {
    let h = head(b, at)?;
    if h.major != major || h.indefinite {
        return Err(bad(WRONG_TYPE, at));
    }
    let r = span(b, h.next, h.arg, at)?;
    let end = r.end;
    Ok((r, end))
}

/// A definite-length byte string.
pub(crate) fn bytes(b: &[u8], at: usize) -> Res<(Range<usize>, usize)> {
    string(b, at, 2)
}

/// A definite-length text string.
pub(crate) fn text(b: &[u8], at: usize) -> Res<(Range<usize>, usize)> {
    string(b, at, 3)
}

pub(crate) fn tag(b: &[u8], at: usize) -> Res<(u64, usize)> {
    let h = head(b, at)?;
    if h.major != 6 {
        return Err(bad(WRONG_TYPE, at));
    }
    Ok((h.arg, h.next))
}

pub(crate) fn is_null(b: &[u8], at: usize) -> bool {
    b.get(at) == Some(&0xf6)
}

/// A walk frame: an open array or map, or a walker's own state.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub left: u32,
    pub indefinite: bool,
    /// For a map: the next item is a value.
    pub value: bool,
    pub kind: u8,
    pub state: u8,
}

pub(crate) const NO_FRAME: Frame = Frame {
    left: 0,
    indefinite: false,
    value: false,
    kind: 0,
    state: 0,
};

/// The chunks of an indefinite-length string of `major`, to its break,
/// each at most `max` bytes.
pub(crate) fn chunks(b: &[u8], mut at: usize, major: u8, max: u64) -> Res<usize> {
    loop {
        match b.get(at) {
            None => return Err(bad(ENDS_EARLY, at)),
            Some(0xff) => return Ok(at + 1),
            Some(_) => {}
        }
        let h = head(b, at)?;
        if h.major != major || h.indefinite {
            return Err(bad(NOT_WELL_FORMED, at));
        }
        if h.arg > max {
            return Err(bad(crate::grammar::BYTES_OVER_64, at));
        }
        at = span(b, h.next, h.arg, at)?.end;
    }
}

/// Push a frame; the stack is the nesting bound, already checked.
pub(crate) fn push(frames: &mut [Frame], depth: &mut usize, f: Frame, at: usize) -> Res<()> {
    *frames.get_mut(*depth).ok_or(bad(TOO_DEEP, at))? = f;
    *depth += 1;
    Ok(())
}

/// After an item ends at `at`: close every array or map it completes.
/// Returns whether another item is expected (false: the walk is over).
pub(crate) fn settle(
    b: &[u8],
    frames: &mut [Frame],
    depth: &mut usize,
    at: &mut usize,
) -> Res<bool> {
    while *depth > 0 {
        let f = &mut frames[*depth - 1];
        if f.indefinite {
            match b.get(*at) {
                None => return Err(bad(ENDS_EARLY, *at)),
                Some(0xff) => {
                    if f.value {
                        return Err(bad(NOT_WELL_FORMED, *at));
                    }
                    *at += 1;
                    *depth -= 1;
                }
                Some(_) => return Ok(true),
            }
        } else if f.left == 0 {
            *depth -= 1;
        } else {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Count the item about to be read against the innermost frame.
pub(crate) fn take(frames: &mut [Frame], depth: usize) {
    if depth > 0 {
        let f = &mut frames[depth - 1];
        if !f.indefinite {
            f.left -= 1;
        }
        if f.kind == MAP {
            f.value = !f.value;
        }
    }
}

/// Frame kinds the generic walk and `take` know.
pub(crate) const ARRAY: u8 = 0;
pub(crate) const MAP: u8 = 1;

/// Walk one well-formed item at `at`, of any shape, and return where it
/// ends. Tags are read in a loop, so a chain of them takes no frame.
pub(crate) fn skip(b: &[u8], mut at: usize, frames: &mut [Frame]) -> Res<usize> {
    // A scalar or a definite string ends right after its header and bytes.
    let h = head(b, at)?;
    match h.major {
        0 | 1 => return Ok(h.next),
        2 | 3 if !h.indefinite => return Ok(span(b, h.next, h.arg, at)?.end),
        _ => {}
    }
    let mut depth = 0;
    loop {
        take(frames, depth);
        let mut h = head(b, at)?;
        while h.major == 6 {
            at = h.next;
            h = head(b, at)?;
        }
        match h.major {
            0 | 1 => at = h.next,
            2 | 3 if h.indefinite => at = chunks(b, h.next, h.major, u64::MAX)?,
            2 | 3 => at = span(b, h.next, h.arg, at)?.end,
            4 | 5 => {
                let n = if h.major == 5 {
                    h.arg.saturating_mul(2)
                } else {
                    h.arg
                };
                if n > b.len() as u64 {
                    return Err(bad(ENDS_EARLY, at));
                }
                let frame = Frame {
                    left: n as u32,
                    indefinite: h.indefinite,
                    kind: if h.major == 5 { MAP } else { ARRAY },
                    ..NO_FRAME
                };
                push(frames, &mut depth, frame, at)?;
                at = h.next;
            }
            _ if h.indefinite => return Err(bad(NOT_WELL_FORMED, at)),
            _ => at = h.next,
        }
        if !settle(b, frames, &mut depth, &mut at)? {
            return Ok(at);
        }
    }
}

fn rank(major: u8) -> u8 {
    if major == 1 {
        0
    } else {
        major
    }
}

/// The order of two items by decoded value: integers by value, strings
/// by their bytes, arrays and maps item by item, tags by number then
/// content, whatever the encoding (header width, definite or indefinite
/// length). Only items the grammar has already read are compared: strings
/// there are definite and nesting is shallow; anything else compares
/// equal, so that a duplicate is refused rather than missed.
pub(crate) fn order(b: &[u8], x: usize, y: usize) -> Ordering {
    // Most keys are byte strings or integers: compare them at once.
    if let (Some((mx, sx)), Some((my, sy))) = (definite_string(b, x), definite_string(b, y)) {
        if mx == my {
            return sx.cmp(sy);
        }
    }
    if let (Some(vx), Some(vy)) = (integer(b, x), integer(b, y)) {
        return vx.cmp(&vy);
    }
    compare(b, x, y, 0).map_or(Ordering::Equal, |r| r.0)
}

/// The value of an integer at `at`, when that is what is there.
fn integer(b: &[u8], at: usize) -> Option<i128> {
    let first = *b.get(at)?;
    let size = match first & 31 {
        n @ 0..=23 => return signed(first >> 5, u64::from(n)),
        24 => 1,
        25 => 2,
        26 => 4,
        27 => 8,
        _ => return None,
    };
    let v = b
        .get(at + 1..at + 1 + size)?
        .iter()
        .fold(0u64, |v, &x| v << 8 | u64::from(x));
    signed(first >> 5, v)
}

fn signed(major: u8, v: u64) -> Option<i128> {
    match major {
        0 => Some(i128::from(v)),
        1 => Some(-1 - i128::from(v)),
        _ => None,
    }
}

/// The major type and bytes of a definite-length byte or text string at
/// `at`, when that is what is there.
fn definite_string(b: &[u8], at: usize) -> Option<(u8, &[u8])> {
    let first = *b.get(at)?;
    let major = first >> 5;
    if major != 2 && major != 3 {
        return None;
    }
    let size = match first & 31 {
        n @ 0..=23 => return Some((major, b.get(at + 1..at + 1 + usize::from(n))?)),
        24 => 1,
        25 => 2,
        26 => 4,
        27 => 8,
        _ => return None,
    };
    // Any header width, as `head` reads it: a 4- or 8-byte length must not
    // send the comparison down the slow path.
    let len = b
        .get(at + 1..at + 1 + size)?
        .iter()
        .fold(0u64, |v, &x| v << 8 | u64::from(x));
    let len = usize::try_from(len).ok()?;
    let start = at + 1 + size;
    Some((major, b.get(start..start.checked_add(len)?)?))
}

fn compare(b: &[u8], x: usize, y: usize, depth: u8) -> Res<(Ordering, usize, usize)> {
    if depth > 32 {
        return Err(bad(TOO_DEEP, x));
    }
    let (hx, hy) = (head(b, x)?, head(b, y)?);
    let by_rank = rank(hx.major).cmp(&rank(hy.major));
    if by_rank != Ordering::Equal {
        return Ok((by_rank, hx.next, hy.next));
    }
    match hx.major {
        0 | 1 => {
            let (vx, nx) = int(b, x)?;
            let (vy, ny) = int(b, y)?;
            Ok((vx.cmp(&vy), nx, ny))
        }
        2 | 3 => {
            let (rx, nx) = string(b, x, hx.major)?;
            let (ry, ny) = string(b, y, hy.major)?;
            Ok((b[rx].cmp(&b[ry]), nx, ny))
        }
        4 | 5 => {
            let (mut sx, mut ax) = open(b, x, hx.major)?;
            let (mut sy, mut ay) = open(b, y, hy.major)?;
            let per = if hx.major == 5 { 2 } else { 1 };
            loop {
                match (sx.next(b, ax)?, sy.next(b, ay)?) {
                    (Next::Done(ex), Next::Done(ey)) => return Ok((Ordering::Equal, ex, ey)),
                    (Next::Done(ex), Next::Item(_)) => return Ok((Ordering::Less, ex, ay)),
                    (Next::Item(_), Next::Done(ey)) => return Ok((Ordering::Greater, ax, ey)),
                    (Next::Item(px), Next::Item(py)) => {
                        let (mut px, mut py) = (px, py);
                        for _ in 0..per {
                            let (o, nx, ny) = compare(b, px, py, depth + 1)?;
                            if o != Ordering::Equal {
                                return Ok((o, nx, ny));
                            }
                            (px, py) = (nx, ny);
                        }
                        (ax, ay) = (px, py);
                    }
                }
            }
        }
        6 => {
            if hx.arg != hy.arg {
                return Ok((hx.arg.cmp(&hy.arg), hx.next, hy.next));
            }
            compare(b, hx.next, hy.next, depth + 1)
        }
        _ => {
            if hx.indefinite || hy.indefinite {
                return Err(bad(NOT_WELL_FORMED, x));
            }
            let o = (b[x] & 31, hx.arg).cmp(&(b[y] & 31, hy.arg));
            Ok((o, hx.next, hy.next))
        }
    }
}

/// Bytes of tokens gathered before they go to the hash.
const TOKENS: usize = 128;

/// Tokens of a decoded value, gathered and hashed.
struct Tokens {
    hash: blake2::Blake2b<blake2::digest::consts::U16>,
    buf: [u8; TOKENS],
    n: usize,
}

impl Tokens {
    fn new() -> Self {
        use blake2::Digest;
        Self {
            hash: blake2::Blake2b::new(),
            buf: [0; TOKENS],
            n: 0,
        }
    }

    fn put(&mut self, bytes: &[u8]) {
        use blake2::Digest;
        if self.n + bytes.len() > TOKENS {
            self.hash.update(&self.buf[..self.n]);
            self.n = 0;
        }
        if bytes.len() > TOKENS {
            self.hash.update(bytes);
        } else {
            self.buf[self.n..self.n + bytes.len()].copy_from_slice(bytes);
            self.n += bytes.len();
        }
    }

    fn finish(mut self) -> [u8; 16] {
        use blake2::Digest;
        self.hash.update(&self.buf[..self.n]);
        self.hash.finalize().into()
    }
}

/// A 128-bit BLAKE2b digest of the decoded value of the item at `at`:
/// integers by value, strings by their bytes, arrays and maps item by
/// item, tags by number, whatever the encoding. Two items have the same
/// digest when [`order`] finds them equal; distinct items have distinct
/// digests unless BLAKE2b collides. The item is read once. An
/// indefinite-length string, which no item compared here holds, gives the
/// zero digest, so that such items are compared in full.
pub(crate) fn digest(b: &[u8], mut at: usize, frames: &mut [Frame]) -> Res<[u8; 16]> {
    let mut hash = Tokens::new();
    let put = |hash: &mut Tokens, bytes: &[u8]| hash.put(bytes);
    let token = |kind: u8, v: u64| {
        let mut t = [0u8; 9];
        t[0] = kind;
        t[1..].copy_from_slice(&v.to_be_bytes());
        t
    };
    let mut depth = 0;
    loop {
        take(frames, depth);
        let mut h = head(b, at)?;
        while h.major == 6 {
            put(&mut hash, &token(b'G', h.arg));
            at = h.next;
            h = head(b, at)?;
        }
        match h.major {
            0 | 1 => {
                put(
                    &mut hash,
                    &token(if h.major == 0 { b'P' } else { b'N' }, h.arg),
                );
                at = h.next;
            }
            2 | 3 if h.indefinite => return Ok([0; 16]),
            2 | 3 => {
                let r = span(b, h.next, h.arg, at)?;
                put(
                    &mut hash,
                    &token(if h.major == 2 { b'B' } else { b'T' }, h.arg),
                );
                put(&mut hash, &b[r.clone()]);
                at = r.end;
            }
            4 | 5 => {
                let n = if h.major == 5 {
                    h.arg.saturating_mul(2)
                } else {
                    h.arg
                };
                if n > b.len() as u64 {
                    return Err(bad(ENDS_EARLY, at));
                }
                put(&mut hash, if h.major == 5 { b"M" } else { b"A" });
                let frame = Frame {
                    left: n as u32,
                    indefinite: h.indefinite,
                    kind: if h.major == 5 { MAP } else { ARRAY },
                    ..NO_FRAME
                };
                push(frames, &mut depth, frame, at)?;
                at = h.next;
            }
            _ if h.indefinite => return Err(bad(NOT_WELL_FORMED, at)),
            _ => {
                put(&mut hash, &[b'S', b[at] & 31]);
                put(&mut hash, &h.arg.to_be_bytes());
                at = h.next;
            }
        }
        // Close what this item completes, marking each end.
        loop {
            if depth == 0 {
                return Ok(hash.finish());
            }
            let f = frames[depth - 1];
            let done = if f.indefinite {
                match b.get(at) {
                    None => return Err(bad(ENDS_EARLY, at)),
                    Some(0xff) if !f.value => {
                        at += 1;
                        true
                    }
                    Some(0xff) => return Err(bad(NOT_WELL_FORMED, at)),
                    Some(_) => false,
                }
            } else {
                f.left == 0
            };
            if !done {
                break;
            }
            put(&mut hash, if f.kind == MAP { b"}" } else { b"]" });
            depth -= 1;
        }
    }
}
