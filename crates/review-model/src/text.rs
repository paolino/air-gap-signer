//! The text of keys, values and rows, as the screen shows it.
//!
//! Every text is produced a character at a time into an [`Out`]: counted
//! to know its width, or clipped and written to a [`Screen`]. Every
//! character of a key or value is printable ASCII: anything else is
//! spelled `\u{hex}`, and a backslash `\\`, so text the font cannot draw,
//! control characters, look-alikes and literal escapes can never show as
//! each other.

use crate::json::{skip_count, string_end, value_at, Node};
use crate::Screen;

/// Takes text a character at a time.
pub(crate) trait Out {
    fn put(&mut self, c: char);
    fn str(&mut self, s: &str) {
        s.chars().for_each(|c| self.put(c));
    }
    /// Whether more text would change nothing: what is given stops early.
    fn done(&self) -> bool {
        false
    }
    /// Printable ASCII, each byte a character.
    fn plain(&mut self, s: &[u8]) {
        for &b in s {
            if self.done() {
                break;
            }
            self.put(b as char);
        }
    }
}

/// Counts characters, up to one past `cap`.
pub(crate) struct Count {
    n: u32,
    cap: u32,
}

impl Out for Count {
    fn put(&mut self, _: char) {
        self.n += 1;
    }
    fn done(&self) -> bool {
        self.n > self.cap
    }
    fn plain(&mut self, s: &[u8]) {
        self.n = self
            .n
            .saturating_add(u32::try_from(s.len()).unwrap_or(u32::MAX));
    }
}

/// Writes characters `skip .. skip + take` of what it is given to a
/// screen, in pieces.
pub(crate) struct Clip<'a, S: Screen> {
    screen: &'a mut S,
    skip: u32,
    take: u32,
    buf: [u8; 64],
    len: usize,
}

impl<'a, S: Screen> Clip<'a, S> {
    pub fn new(screen: &'a mut S, skip: u32, take: u32) -> Self {
        Self {
            screen,
            skip,
            take,
            buf: [0; 64],
            len: 0,
        }
    }

    pub fn all(screen: &'a mut S) -> Self {
        Self::new(screen, 0, u32::MAX)
    }

    fn flush(&mut self) {
        if self.len > 0 {
            // Only whole characters are ever buffered.
            if let Ok(s) = core::str::from_utf8(&self.buf[..self.len]) {
                self.screen.text(s);
            }
            self.len = 0;
        }
    }
}

impl<S: Screen> Out for Clip<'_, S> {
    fn put(&mut self, c: char) {
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        if self.take == 0 {
            return;
        }
        self.take -= 1;
        if self.len + 4 > self.buf.len() {
            self.flush();
        }
        self.len += c.encode_utf8(&mut self.buf[self.len..]).len();
    }
    fn done(&self) -> bool {
        self.skip == 0 && self.take == 0
    }
    fn plain(&mut self, s: &[u8]) {
        let skip = s.len().min(self.skip as usize);
        self.skip -= skip as u32;
        let s = &s[skip..];
        let take = s.len().min(self.take as usize);
        self.take -= take as u32;
        if take > 0 {
            self.flush();
            self.screen
                .text(core::str::from_utf8(&s[..take]).unwrap_or(""));
        }
    }
}

impl<S: Screen> Drop for Clip<'_, S> {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Writes a value as page rows, each one column in and `width` wide:
/// `rows` rows from character `skip` on, from one reading of the value.
pub(crate) struct Rows<'a, S: Screen> {
    clip: Clip<'a, S>,
    width: u32,
    rows: u32,
    col: u32,
}

impl<'a, S: Screen> Rows<'a, S> {
    pub fn new(screen: &'a mut S, skip: u32, rows: u32, width: u32) -> Self {
        Self {
            clip: Clip::new(screen, skip, u32::MAX),
            width,
            rows,
            col: 0,
        }
    }
}

impl<S: Screen> Out for Rows<'_, S> {
    fn put(&mut self, c: char) {
        if self.clip.skip > 0 {
            self.clip.skip -= 1;
            return;
        }
        if self.rows == 0 {
            return;
        }
        if self.col == 0 {
            self.clip.screen.begin_row(crate::RowMarks::default());
            self.clip.screen.text(" ");
        }
        self.clip.put(c);
        self.col += 1;
        if self.col == self.width {
            self.clip.flush();
            self.clip.screen.end_row();
            self.col = 0;
            self.rows -= 1;
        }
    }
    fn done(&self) -> bool {
        self.clip.skip == 0 && self.rows == 0
    }
    fn plain(&mut self, s: &[u8]) {
        let skip = s.len().min(self.clip.skip as usize);
        self.clip.skip -= skip as u32;
        let mut s = &s[skip..];
        while !s.is_empty() && self.rows > 0 {
            if self.col == 0 {
                self.clip.screen.begin_row(crate::RowMarks::default());
                self.clip.screen.text(" ");
            }
            let n = s.len().min((self.width - self.col) as usize);
            self.clip.flush();
            self.clip
                .screen
                .text(core::str::from_utf8(&s[..n]).unwrap_or(""));
            s = &s[n..];
            self.col += n as u32;
            if self.col == self.width {
                self.clip.screen.end_row();
                self.col = 0;
                self.rows -= 1;
            }
        }
    }
}

impl<S: Screen> Drop for Rows<'_, S> {
    fn drop(&mut self) {
        if self.col > 0 {
            self.clip.flush();
            self.clip.screen.end_row();
        }
    }
}

/// Decimal digits of `n`.
pub(crate) fn number(out: &mut impl Out, n: u32) {
    let mut digits = [0u8; 10];
    let mut k = 0;
    let mut n = n;
    loop {
        digits[k] = b'0' + (n % 10) as u8;
        k += 1;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for d in digits[..k].iter().rev() {
        out.put(*d as char);
    }
}

fn hex(t: &[u8], i: usize) -> u32 {
    t[i..i + 4]
        .iter()
        .fold(0, |v, &c| v * 16 + (c as char).to_digit(16).unwrap_or(0))
}

/// The characters of the JSON string at `i`, unescaped, to `f`, until `f`
/// says to stop.
fn unescape(t: &[u8], i: usize, mut f: impl FnMut(char) -> bool) {
    let end = string_end(t, i) - 1;
    let mut i = i + 1;
    while i < end {
        match t[i] {
            b'\\' => {
                let c = match t[i + 1] {
                    b'b' => '\u{8}',
                    b'f' => '\u{c}',
                    b'n' => '\n',
                    b'r' => '\r',
                    b't' => '\t',
                    b'u' => {
                        let v = hex(t, i + 2);
                        if (0xD800..0xDC00).contains(&v) {
                            let low = hex(t, i + 8);
                            i += 6;
                            char::from_u32(0x10000 + ((v - 0xD800) << 10) + (low - 0xDC00))
                                .unwrap_or('\u{fffd}')
                        } else {
                            char::from_u32(v).unwrap_or('\u{fffd}')
                        }
                    }
                    c => c as char,
                };
                i += if t[i + 1] == b'u' { 6 } else { 2 };
                if !f(c) {
                    return;
                }
            }
            b => {
                // The text is a `&str`: decode one UTF-8 character.
                let width = match b {
                    0x00..=0x7f => 1,
                    0xc0..=0xdf => 2,
                    0xe0..=0xef => 3,
                    _ => 4,
                };
                let c = core::str::from_utf8(&t[i..i + width])
                    .ok()
                    .and_then(|s| s.chars().next())
                    .unwrap_or('\u{fffd}');
                i += width;
                if !f(c) {
                    return;
                }
            }
        }
    }
}

/// `c` as the screen shows it.
fn printable(out: &mut impl Out, c: char) {
    match c {
        '\\' => out.str("\\\\"),
        ' '..='~' => out.put(c),
        _ => {
            out.str("\\u{");
            let v = c as u32;
            let mut started = false;
            for shift in (0..8).rev() {
                let d = (v >> (shift * 4)) & 0xf;
                if d != 0 || started || shift == 0 {
                    started = true;
                    out.put(core::char::from_digit(d, 16).unwrap_or('0'));
                }
            }
            out.put('}');
        }
    }
}

/// The label of `n`: its key, `_i` for a list item, `[i]` for an item of
/// a top-level list; `None` for the top-level scalar and the root.
pub(crate) fn label(t: &[u8], n: Node, out: &mut impl Out) -> bool {
    if n.keyed() {
        if let Some(raw) = plain(t, n.start as usize) {
            out.plain(raw);
            return true;
        }
        unescape(t, n.start as usize, |c| {
            printable(out, c);
            !out.done()
        });
        true
    } else if let Some((i, top)) = n.index() {
        out.put(if top { '[' } else { '_' });
        number(out, i);
        if top {
            out.put(']');
        }
        true
    } else {
        false
    }
}

/// The value of a leaf `n` as a row shows it.
pub(crate) fn value(t: &[u8], n: Node, out: &mut impl Out) {
    let v = value_at(t, n);
    match t[v] {
        b'"' => {
            // Quote a string that is empty or has blanks at either end,
            // so it never shows as nothing.
            if let Some(raw) = plain(t, v) {
                let quote = raw.first().is_none_or(|&b| b == b' ') || raw.last() == Some(&b' ');
                if quote {
                    out.put('"');
                }
                out.plain(raw);
                if quote {
                    out.put('"');
                }
                return;
            }
            let mut first = None;
            unescape(t, v, |c| {
                first = Some(c);
                false
            });
            let last = last_char(t, v, string_end(t, v) - 1);
            let quote =
                first.is_none_or(char::is_whitespace) || last.is_some_and(char::is_whitespace);
            if quote {
                out.put('"');
            }
            unescape(t, v, |c| {
                printable(out, c);
                !out.done()
            });
            if quote {
                out.put('"');
            }
        }
        b'{' => out.str("{}"),
        b'[' => out.str("[0 items]"),
        _ => {
            let end = skip_count(t, v).0;
            out.plain(&t[v..end]);
        }
    }
}

/// An entry's whole text: the label for a group; `label: value`, or the
/// bare value, for a leaf.
pub(crate) fn full(t: &[u8], n: Node, group: bool, out: &mut impl Out) {
    if group {
        label(t, n, out);
    } else {
        if label(t, n, out) {
            out.str(": ");
        }
        value(t, n, out);
    }
}

pub(crate) fn width(f: impl FnOnce(&mut Count)) -> u32 {
    let mut c = Count {
        n: 0,
        cap: u32::MAX,
    };
    f(&mut c);
    c.n
}

/// Whether the text is longer than `limit`, reading no further than needed.
pub(crate) fn exceeds(limit: u32, f: impl FnOnce(&mut Count)) -> bool {
    let mut c = Count { n: 0, cap: limit };
    f(&mut c);
    c.n > limit
}

/// Write `len` characters of `text` cut in the middle with `…` to at most
/// `room` columns.
pub(crate) fn ellipsized<S: Screen>(
    screen: &mut S,
    len: u32,
    room: u32,
    text: impl Fn(&mut Clip<'_, S>),
) {
    if len <= room {
        text(&mut Clip::all(screen));
        return;
    }
    let keep = room.saturating_sub(1);
    let head = keep.div_ceil(2);
    let tail = keep - head;
    text(&mut Clip::new(screen, 0, head));
    screen.text("…");
    text(&mut Clip::new(screen, len - tail, tail));
}

pub(crate) fn spaces<S: Screen>(screen: &mut S, n: u32) {
    let mut c = Clip::all(screen);
    (0..n).for_each(|_| c.put(' '));
}

/// The last character of the JSON string whose quotes are at `open` and
/// `close`, read from its end.
fn last_char(t: &[u8], open: usize, close: usize) -> Option<char> {
    if close == open + 1 {
        return None;
    }
    // Whether the backslash at `p` starts an escape (is not itself escaped).
    let starts = |p: usize| {
        let mut q = p;
        while q > open + 1 && t[q - 1] == b'\\' {
            q -= 1;
        }
        (p - q).is_multiple_of(2)
    };
    if close >= open + 7 && t[close - 6] == b'\\' && t[close - 5] == b'u' && starts(close - 6) {
        let v = hex(t, close - 4);
        if (0xDC00..0xE000).contains(&v) {
            let high = hex(t, close - 10);
            return char::from_u32(0x10000 + ((high - 0xD800) << 10) + (v - 0xDC00));
        }
        return char::from_u32(v);
    }
    if close >= open + 3 && t[close - 2] == b'\\' && starts(close - 2) {
        return Some(match t[close - 1] {
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            c => c as char,
        });
    }
    let mut s = close - 1;
    while t[s] & 0xC0 == 0x80 {
        s -= 1;
    }
    core::str::from_utf8(&t[s..close]).ok()?.chars().next()
}

/// The bytes of the JSON string at `i` when every one is printable ASCII
/// and none is a backslash: then each byte is the character shown.
fn plain(t: &[u8], i: usize) -> Option<&[u8]> {
    let raw = &t[i + 1..string_end(t, i) - 1];
    raw.iter()
        .all(|&b| (0x20..0x7f).contains(&b) && b != b'\\')
        .then_some(raw)
}
