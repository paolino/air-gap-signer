//! Reading the review's JSON text: checking it, and walking its entries.
//!
//! The text is checked once ([`check`]); everything else reads text known
//! to be well formed, so it skips without checking again.

use crate::MAX_DEPTH;

/// Why a text is refused: the byte where it goes wrong, and the rule.
pub(crate) type Refusal = (usize, &'static str);

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

pub(crate) fn skip_ws(t: &[u8], mut i: usize) -> usize {
    while i < t.len() && is_ws(t[i]) {
        i += 1;
    }
    i
}

/// Check that `t` is one JSON value by RFC 8259, nested at most
/// [`MAX_DEPTH`] deep, with every `\u` surrogate paired.
pub(crate) fn check(t: &[u8]) -> Result<(), Refusal> {
    // Bit d: the container open at depth d + 1 is an object.
    let mut objects: u128 = 0;
    let mut depth = 0usize;
    let mut i = skip_ws(t, 0);
    'value: loop {
        // A value starts at `i`.
        let Some(&b) = t.get(i) else {
            return Err((i, "expected a value"));
        };
        match b {
            b'{' | b'[' => {
                if depth == MAX_DEPTH {
                    return Err((i, "nested deeper than 127 levels"));
                }
                let object = b == b'{';
                if object {
                    objects |= 1 << depth;
                } else {
                    objects &= !(1 << depth);
                }
                depth += 1;
                i = skip_ws(t, i + 1);
                let close = if object { b'}' } else { b']' };
                if t.get(i) == Some(&close) {
                    depth -= 1;
                    i += 1;
                } else {
                    if object {
                        i = key(t, i)?;
                    }
                    continue 'value;
                }
            }
            b'"' => i = string(t, i)?,
            b't' => i = literal(t, i, b"true")?,
            b'f' => i = literal(t, i, b"false")?,
            b'n' => i = literal(t, i, b"null")?,
            b'-' | b'0'..=b'9' => i = number(t, i)?,
            _ => return Err((i, "expected a value")),
        }
        // A value ended at `i`: what follows it.
        loop {
            i = skip_ws(t, i);
            if depth == 0 {
                return if i == t.len() {
                    Ok(())
                } else {
                    Err((i, "trailing characters after the value"))
                };
            }
            let object = objects & (1 << (depth - 1)) != 0;
            match (t.get(i), object) {
                (Some(b','), _) => {
                    i = skip_ws(t, i + 1);
                    if object {
                        i = key(t, i)?;
                    }
                    continue 'value;
                }
                (Some(b'}'), true) | (Some(b']'), false) => {
                    depth -= 1;
                    i += 1;
                }
                (_, true) => return Err((i, "expected `,` or `}` after an object member")),
                (_, false) => return Err((i, "expected `,` or `]` after a list item")),
            }
        }
    }
}

/// A key and its colon at `i`; where the value starts.
fn key(t: &[u8], i: usize) -> Result<usize, Refusal> {
    if t.get(i) != Some(&b'"') {
        return Err((i, "expected a key in double quotes"));
    }
    let i = skip_ws(t, string(t, i)?);
    if t.get(i) != Some(&b':') {
        return Err((i, "expected `:` after a key"));
    }
    Ok(skip_ws(t, i + 1))
}

fn literal(t: &[u8], i: usize, word: &[u8]) -> Result<usize, Refusal> {
    if t[i..].starts_with(word) {
        Ok(i + word.len())
    } else {
        Err((i, "expected `true`, `false` or `null`"))
    }
}

fn digits(t: &[u8], mut i: usize) -> usize {
    while i < t.len() && t[i].is_ascii_digit() {
        i += 1;
    }
    i
}

fn number(t: &[u8], start: usize) -> Result<usize, Refusal> {
    let mut i = start;
    if t[i] == b'-' {
        i += 1;
    }
    match t.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => i = digits(t, i),
        _ => return Err((i, "expected a digit")),
    }
    if t.get(i) == Some(&b'.') {
        let after = digits(t, i + 1);
        if after == i + 1 {
            return Err((after, "expected a digit after `.`"));
        }
        i = after;
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(t.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let after = digits(t, i);
        if after == i {
            return Err((i, "expected a digit in the exponent"));
        }
        i = after;
    }
    Ok(i)
}

fn hex4(t: &[u8], i: usize) -> Result<u32, Refusal> {
    let mut v = 0;
    for k in 0..4 {
        let d = match t.get(i + k) {
            Some(&c) => (c as char).to_digit(16),
            None => None,
        };
        match d {
            Some(d) => v = v * 16 + d,
            None => return Err((i + k, "expected four hex digits after `\\u`")),
        }
    }
    Ok(v)
}

/// A string at `i` (its opening quote); the byte after its closing quote.
fn string(t: &[u8], i: usize) -> Result<usize, Refusal> {
    let mut i = i + 1;
    loop {
        match t.get(i) {
            None => return Err((i, "the string never ends")),
            Some(b'"') => return Ok(i + 1),
            Some(b'\\') => match t.get(i + 1) {
                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => i += 2,
                Some(b'u') => {
                    let v = hex4(t, i + 2)?;
                    match v {
                        0xD800..=0xDBFF => {
                            if t.get(i + 6) != Some(&b'\\') || t.get(i + 7) != Some(&b'u') {
                                return Err((i, "a lone leading surrogate in `\\u` escapes"));
                            }
                            let low = hex4(t, i + 8)?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err((i + 6, "a leading surrogate without a trailing one"));
                            }
                            i += 12;
                        }
                        0xDC00..=0xDFFF => {
                            return Err((i, "a lone trailing surrogate in `\\u` escapes"))
                        }
                        _ => i += 6,
                    }
                }
                _ => return Err((i, "an unknown escape")),
            },
            Some(&c) if c < 0x20 => return Err((i, "a control character inside a string")),
            Some(_) => i += 1,
        }
    }
}

// ---- Walking a checked text --------------------------------------------

/// `Node::item` of an object member.
pub(crate) const KEYED: u32 = u32::MAX;
/// `Node::item` of a top-level scalar, shown without a key.
pub(crate) const BARE: u32 = u32::MAX - 1;
/// `Node::item` of the root.
pub(crate) const ROOT: u32 = u32::MAX - 2;
/// Set in `Node::item` on the items of a top-level list, labelled `[i]`.
pub(crate) const TOP_ITEM: u32 = 1 << 31;

/// An entry: where it starts (its key's quote, or its value), its rank in
/// the order of the text, and how it is labelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Node {
    pub start: u32,
    pub rank: u32,
    /// [`KEYED`], [`BARE`], [`ROOT`], or a list index, with [`TOP_ITEM`]
    /// set at the top level.
    pub item: u32,
}

impl Node {
    pub fn keyed(&self) -> bool {
        self.item == KEYED
    }
    /// The list index of an item.
    pub fn index(&self) -> Option<(u32, bool)> {
        (self.item < ROOT).then_some((self.item & !TOP_ITEM, self.item & TOP_ITEM != 0))
    }
}

/// The byte after the string at `i`.
pub(crate) fn string_end(t: &[u8], mut i: usize) -> usize {
    i += 1;
    loop {
        match t[i] {
            b'"' => return i + 1,
            b'\\' => i += 2,
            _ => i += 1,
        }
    }
}

/// Where `n`'s value starts.
pub(crate) fn value_at(t: &[u8], n: Node) -> usize {
    let s = n.start as usize;
    if n.keyed() {
        skip_ws(t, skip_ws(t, string_end(t, s)) + 1)
    } else {
        s
    }
}

/// The value at `i`: where it ends, and how many values it holds, itself
/// included.
pub(crate) fn skip_count(t: &[u8], i: usize) -> (usize, u32) {
    match t[i] {
        b'"' => (string_end(t, i), 1),
        b'{' | b'[' => {
            let mut depth = 0u32;
            let mut count = 0u32;
            // Bit d: the container at depth d is an object; `key` whether
            // the next string there is a key.
            let mut objects: u128 = 0;
            let mut key = false;
            let mut i = i;
            loop {
                match t[i] {
                    b'{' | b'[' => {
                        count += 1;
                        if t[i] == b'{' {
                            objects |= 1 << depth;
                            key = true;
                        } else {
                            objects &= !(1 << depth);
                            key = false;
                        }
                        depth += 1;
                        i += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            return (i, count);
                        }
                    }
                    b'"' => {
                        if !key {
                            count += 1;
                        }
                        key = false;
                        i = string_end(t, i);
                    }
                    b',' => {
                        key = objects & (1 << (depth - 1)) != 0;
                        i += 1;
                    }
                    b':' => i += 1,
                    b if is_ws(b) => i += 1,
                    _ => {
                        count += 1;
                        while i < t.len() && !matches!(t[i], b',' | b']' | b'}') && !is_ws(t[i]) {
                            i += 1;
                        }
                    }
                }
            }
        }
        _ => {
            let mut j = i;
            while j < t.len() && !matches!(t[j], b',' | b']' | b'}') && !is_ws(t[j]) {
                j += 1;
            }
            (j, 1)
        }
    }
}

/// Whether the value at `i` is a list or object with entries.
pub(crate) fn is_group_at(t: &[u8], i: usize) -> bool {
    matches!(t[i], b'{' | b'[') && !matches!(t[skip_ws(t, i + 1)], b'}' | b']')
}

/// The first entry of the group `n`, whose value starts at `v`.
pub(crate) fn first_child(t: &[u8], n: Node, v: usize) -> Option<Node> {
    if n.item == ROOT && !matches!(t[v], b'{' | b'[') {
        return Some(Node {
            start: v as u32,
            rank: 1,
            item: BARE,
        });
    }
    if !is_group_at(t, v) {
        return None;
    }
    let item = if t[v] == b'{' {
        KEYED
    } else if n.item == ROOT {
        TOP_ITEM
    } else {
        0
    };
    Some(Node {
        start: skip_ws(t, v + 1) as u32,
        rank: n.rank + 1,
        item,
    })
}

/// The entry after `n` in its parent, and where `n` ends.
pub(crate) fn next_sibling(t: &[u8], n: Node) -> (Option<Node>, usize) {
    let (end, count) = skip_count(t, value_at(t, n));
    if n.item == BARE {
        return (None, end);
    }
    let i = skip_ws(t, end);
    if t[i] != b',' {
        return (None, end);
    }
    let item = if n.keyed() { KEYED } else { n.item + 1 };
    (
        Some(Node {
            start: skip_ws(t, i + 1) as u32,
            rank: n.rank + count,
            item,
        }),
        end,
    )
}

/// The byte after a value that holds no entries: a scalar, `{}` or `[]`.
fn leaf_end(t: &[u8], v: usize) -> usize {
    match t[v] {
        b'{' | b'[' => skip_ws(t, v + 1) + 1,
        _ => skip_count(t, v).0,
    }
}

#[derive(Clone, Copy)]
struct Frame {
    /// Where the next entry starts; `None` once the list or object closed,
    /// or while an entry's own entries are being visited.
    next: Option<u32>,
    /// The `item` of the next entry.
    item: u32,
}

/// Every entry under a node, in the order of the text, with its depth
/// below that node (1 for its children). Each byte is read once.
pub(crate) struct Descendants<'t> {
    t: &'t [u8],
    frames: [Frame; MAX_DEPTH + 2],
    depth: usize,
    rank: u32,
}

impl<'t> Descendants<'t> {
    pub fn new(t: &'t [u8], n: Node) -> Self {
        let mut frames = [Frame {
            next: None,
            item: 0,
        }; MAX_DEPTH + 2];
        let first = first_child(t, n, value_at(t, n));
        frames[1] = Frame {
            next: first.map(|c| c.start),
            item: first.map_or(0, |c| c.item),
        };
        Self {
            t,
            frames,
            depth: 1,
            rank: n.rank + 1,
        }
    }

    /// After a value of the frame at `depth` ends at `end`: the next entry
    /// there, or the byte after the bracket that closes it.
    fn after(&mut self, depth: usize, end: usize) -> Result<(), usize> {
        let i = skip_ws(self.t, end);
        if self.t.get(i) == Some(&b',') {
            self.frames[depth].next = Some(skip_ws(self.t, i + 1) as u32);
            Ok(())
        } else {
            self.frames[depth].next = None;
            Err(i + 1)
        }
    }
}

impl Iterator for Descendants<'_> {
    type Item = (Node, usize);

    fn next(&mut self) -> Option<(Node, usize)> {
        loop {
            if self.depth == 0 {
                return None;
            }
            let depth = self.depth;
            let Some(start) = self.frames[depth].next else {
                // This list or object is done: so is the entry holding it.
                self.depth -= 1;
                if self.depth == 0 {
                    return None;
                }
                // `close` is the byte after the closing bracket.
                let close = self.frames[depth].item;
                if let Err(after) = self.after(self.depth, close as usize) {
                    self.frames[self.depth].item = after as u32;
                }
                continue;
            };
            let item = self.frames[depth].item;
            let node = Node {
                start,
                rank: self.rank,
                item,
            };
            self.rank += 1;
            if item == BARE {
                self.frames[depth].next = None;
                self.frames[depth].item = self.t.len() as u32;
                return Some((node, depth));
            }
            // The label the next entry here will have.
            let following = if item == KEYED { KEYED } else { item + 1 };
            let v = value_at(self.t, node);
            match first_child(self.t, node, v) {
                Some(child) => {
                    self.frames[depth].next = None;
                    self.frames[depth].item = following;
                    self.depth += 1;
                    self.frames[self.depth] = Frame {
                        next: Some(child.start),
                        item: child.item,
                    };
                }
                None => {
                    self.frames[depth].item = following;
                    if let Err(after) = self.after(depth, leaf_end(self.t, v)) {
                        self.frames[depth].item = after as u32;
                    }
                }
            }
            return Some((node, depth));
        }
    }
}
