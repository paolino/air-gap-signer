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
}

/// Counts characters.
#[derive(Default)]
pub(crate) struct Count(pub u32);

impl Out for Count {
    fn put(&mut self, _: char) {
        self.0 += 1;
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
}

impl<S: Screen> Drop for Clip<'_, S> {
    fn drop(&mut self) {
        self.flush();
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

/// The characters of the JSON string at `i`, unescaped, to `f`.
fn unescape(t: &[u8], i: usize, mut f: impl FnMut(char)) {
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
                f(c);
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
                f(c);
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
        unescape(t, n.start as usize, |c| printable(out, c));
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
            let (mut first, mut last, mut any) = (' ', ' ', false);
            unescape(t, v, |c| {
                if !any {
                    first = c;
                }
                any = true;
                last = c;
            });
            let quote = !any || first.is_whitespace() || last.is_whitespace();
            if quote {
                out.put('"');
            }
            unescape(t, v, |c| printable(out, c));
            if quote {
                out.put('"');
            }
        }
        b'{' => out.str("{}"),
        b'[' => out.str("[0 items]"),
        _ => {
            let end = skip_count(t, v).0;
            t[v..end].iter().for_each(|&b| out.put(b as char));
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
    let mut c = Count::default();
    f(&mut c);
    c.0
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
