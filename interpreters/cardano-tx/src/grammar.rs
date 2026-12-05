//! The grammar pass: check a whole Conway transaction against what the
//! ledger reads, and record where the review's fields are. Nothing is
//! written. The rules and their sources: `docs/dev/streaming-decoder.md`,
//! "Faithful to the ledger".

use crate::cbor::{
    array, bad, bytes, chunks, digest, head, int, is_null, map, order, push, skip, span, tag, take,
    text, uint, Frame, Next, Res, Seq, ARRAY, ENDS_EARLY, MAP, NO_FRAME, WRONG_COUNT, WRONG_TYPE,
};
use crate::sort::heapsort;
use crate::stream::{Checked, Network, Refusal, Workspace};
use core::ops::Range;

pub(crate) const NOT_FOUR: &str = "a transaction is an array of four items";
pub(crate) const TRAILING: &str = "bytes follow the transaction";
pub(crate) const UNKNOWN_FIELD: &str = "a field the ledger does not know";
pub(crate) const KEY_TWICE: &str = "a key appears twice";
pub(crate) const ELEMENT_TWICE: &str = "an element appears twice";
pub(crate) const MISSING: &str = "a required field is missing";
pub(crate) const EMPTY: &str = "a set or map the ledger requires to be non-empty is empty";
pub(crate) const NO_INPUTS: &str = "the transaction has no inputs";
pub(crate) const ZERO_QUANTITY: &str = "an asset quantity is zero";
pub(crate) const EMPTY_POLICY: &str = "a policy holds no assets";
pub(crate) const TOO_BIG: &str = "a multi-asset value is too big to compact";
pub(crate) const OUT_OF_RANGE: &str = "an integer is out of range";
pub(crate) const WRONG_LENGTH: &str = "a byte string has the wrong length";
pub(crate) const BAD_TEXT: &str = "a text string is longer than 128 bytes or not UTF-8";
pub(crate) const NETWORK: &str = "an address is on a network other than 0 or 1";
pub(crate) const NOT_PAYMENT: &str = "an output address is not a payment address";
pub(crate) const POINTER: &str = "a pointer address field is too wide or not in shortest form";
pub(crate) const BYRON_LONG: &str = "a Byron address is longer than 128 bytes";
pub(crate) const BYRON_FORM: &str = "a Byron address is not in canonical form";
pub(crate) const BYRON_CRC: &str = "a Byron address checksum does not match";
pub(crate) const REWARD_ACCOUNT: &str = "a reward account is malformed";
pub(crate) const NOT_TAG_24: &str = "a datum or script is not wrapped in tag 24";
pub(crate) const NOT_ONE_ITEM: &str = "embedded CBOR is not exactly one item";
pub(crate) const PLUTUS_DATA: &str = "Plutus data has an item the ledger does not read";
pub(crate) const BYTES_OVER_64: &str = "a Plutus byte string chunk is longer than 64 bytes";
pub(crate) const NATIVE_SCRIPT: &str = "a native script is malformed";
pub(crate) const CERT_KIND: &str = "a certificate kind the Conway ledger refuses";
pub(crate) const ACTION_KIND: &str = "a governance action kind the ledger does not know";
pub(crate) const INTERVAL: &str = "a unit interval is not between 0 and 1";
pub(crate) const NOT_POSITIVE: &str = "a value that must be positive is zero";
pub(crate) const TABLE_FULL: &str = "more map keys than the input can hold";

/// Body keys 0 to 22 less 6, 10 and 12.
const BODY_KEYS: u64 = 0x7f_ffff & !(1 << 6 | 1 << 10 | 1 << 12);
/// Protocol parameter update keys 0 to 11 and 16 to 33.
const PARAMETER_KEYS: u64 = 0x3_ffff_0fff;

/// Check `b`, a whole transaction already within the size and nesting
/// bounds.
pub(crate) fn check(b: &[u8], ws: &mut Workspace) -> Res<Checked> {
    ws.top = 0;
    let mut g = G {
        b,
        ws,
        shelley: false,
        testnet: false,
    };
    let not_four = |e| match e {
        Refusal::Malformed { what, at } if what == WRONG_COUNT => bad(NOT_FOUR, at),
        e => e,
    };
    let (mut seq, at) = array(b, 0)?;
    let body_at = seq.item(b, at).map_err(not_four)?;
    let mut fields = [None; 23];
    let body_end = g.body(body_at, &mut fields)?;
    let at = seq.item(b, body_end).map_err(not_four)?;
    let at = g.witness_set(at)?;
    let at = seq.item(b, at).map_err(not_four)?;
    let at = match b.get(at) {
        Some(0xf4 | 0xf5) => at + 1,
        _ => return Err(bad(WRONG_TYPE, at)),
    };
    let at = seq.item(b, at).map_err(not_four)?;
    let at = if is_null(b, at) {
        at + 1
    } else {
        g.auxiliary_data(at)?
    };
    let end = seq.end(b, at).map_err(not_four)?;
    if end != b.len() {
        return Err(bad(TRAILING, end));
    }
    Ok(Checked {
        body: body_at..body_end,
        fields,
        network: match (g.shelley, g.testnet) {
            (false, _) => None,
            (true, true) => Some(Network::Testnet),
            (true, false) => Some(Network::Mainnet),
        },
    })
}

struct G<'a, 'w> {
    b: &'a [u8],
    ws: &'w mut Workspace,
    /// Some output pays to a Shelley address; some to a testnet one.
    shelley: bool,
    testnet: bool,
}

/// A reader of one item: where it starts, to where it ends.
type Item<'a, 'w> = fn(&mut G<'a, 'w>, usize) -> Res<usize>;

impl<'a, 'w> G<'a, 'w> {
    // --- the key table -------------------------------------------------

    fn mark(&self) -> usize {
        self.ws.top
    }

    fn remember(&mut self, at: usize) -> Res<()> {
        let slot = self
            .ws
            .keys
            .get_mut(self.ws.top)
            .ok_or(bad(TABLE_FULL, at))?;
        *slot = at as u16;
        self.ws.top += 1;
        Ok(())
    }

    /// Refuse two equal items among those remembered since `mark`, then
    /// forget them.
    ///
    /// Flat items (byte strings of at most 32 bytes, integers) are sorted
    /// and compared directly: a comparison reads at most 32 bytes.
    /// Structured items (arrays, maps, tags) are each read once into a
    /// digest of their decoded value; the digests are sorted, and only
    /// items of equal digest are compared in full. So the work is linear in
    /// the items' bytes plus k log k comparisons of 16 bytes, whatever their
    /// order or shared prefixes, and a full comparison runs only where the
    /// digests agree: on a duplicate, which ends the check, or on a BLAKE2b
    /// collision. The equality is [`order`]'s, as before.
    fn unique(&mut self, mark: usize, what: &'static str) -> Res<()> {
        // A measurement build scans nothing after its sort does nothing.
        let scan = |k: usize| if cfg!(feature = "measure-sort") { 0 } else { k };
        let b = self.b;
        let Workspace {
            keys,
            top,
            digests,
            frames,
        } = &mut *self.ws;
        let items = &mut keys[mark..*top];
        let structured = items
            .first()
            .is_some_and(|&p| matches!(b[usize::from(p)] >> 5, 4..=6));
        let k_flat = items.len();
        if !structured {
            heapsort(items, |&x, &y| {
                order(b, usize::from(x), usize::from(y)).is_lt()
            });
            for pair in items.windows(2).take(scan(k_flat)) {
                crate::sort::counted(1);
                if order(b, usize::from(pair[0]), usize::from(pair[1])).is_eq() {
                    return Err(bad(what, usize::from(pair[0].max(pair[1]))));
                }
            }
        } else {
            let k = items.len();
            let entries = digests.get_mut(..k).ok_or(bad(TABLE_FULL, b.len()))?;
            for (entry, &p) in entries.iter_mut().zip(items.iter()) {
                *entry = (digest(b, usize::from(p), frames)?, p);
            }
            heapsort(entries, |x, y| x.0 < y.0);
            let mut i = 0;
            while i < scan(k) {
                let run = entries[i..]
                    .iter()
                    .take_while(|e| e.0 == entries[i].0)
                    .count();
                for x in i..i + run {
                    for y in x + 1..i + run {
                        crate::sort::counted(1);
                        let (px, py) = (entries[x].1, entries[y].1);
                        if order(b, usize::from(px), usize::from(py)).is_eq() {
                            return Err(bad(what, usize::from(px.max(py))));
                        }
                    }
                }
                i += run;
            }
        }
        *top = mark;
        Ok(())
    }

    // --- shapes --------------------------------------------------------

    fn uint_max(&mut self, at: usize, max: u64) -> Res<usize> {
        let (v, next) = uint(self.b, at)?;
        if v > max {
            return Err(bad(OUT_OF_RANGE, at));
        }
        Ok(next)
    }

    fn u16(&mut self, at: usize) -> Res<usize> {
        self.uint_max(at, 0xffff)
    }

    fn u32(&mut self, at: usize) -> Res<usize> {
        self.uint_max(at, 0xffff_ffff)
    }

    fn coin(&mut self, at: usize) -> Res<usize> {
        Ok(uint(self.b, at)?.1)
    }

    fn int64(&mut self, at: usize) -> Res<usize> {
        let (v, next) = int(self.b, at)?;
        if v < i128::from(i64::MIN) || v > i128::from(i64::MAX) {
            return Err(bad(OUT_OF_RANGE, at));
        }
        Ok(next)
    }

    fn any_bytes(&mut self, at: usize) -> Res<usize> {
        Ok(bytes(self.b, at)?.1)
    }

    fn hash(&mut self, at: usize, n: usize) -> Res<usize> {
        let (r, next) = bytes(self.b, at)?;
        if r.len() != n {
            return Err(bad(WRONG_LENGTH, at));
        }
        Ok(next)
    }

    fn hash28(&mut self, at: usize) -> Res<usize> {
        self.hash(at, 28)
    }

    fn hash32(&mut self, at: usize) -> Res<usize> {
        self.hash(at, 32)
    }

    fn text128(&mut self, at: usize) -> Res<usize> {
        let (r, next) = text(self.b, at)?;
        if r.len() > 128 || core::str::from_utf8(&self.b[r]).is_err() {
            return Err(bad(BAD_TEXT, at));
        }
        Ok(next)
    }

    fn nullable(&mut self, at: usize, item: Item<'a, 'w>) -> Res<usize> {
        if is_null(self.b, at) {
            Ok(at + 1)
        } else {
            item(self, at)
        }
    }

    /// The next items of `seq`, each read by its reader in turn.
    fn fields(&mut self, seq: &mut Seq, mut at: usize, items: &[Item<'a, 'w>]) -> Res<usize> {
        for item in items {
            let p = seq.item(self.b, at)?;
            at = item(self, p)?;
        }
        Ok(at)
    }

    /// A fixed array.
    fn tuple(&mut self, at: usize, items: &[Item<'a, 'w>]) -> Res<usize> {
        let (mut seq, at) = array(self.b, at)?;
        let at = self.fields(&mut seq, at, items)?;
        seq.end(self.b, at)
    }

    /// An array whose first item, an unsigned integer, says what follows:
    /// the array, the kind, where the kind is, and where the rest starts.
    fn open_variant(&mut self, at: usize) -> Res<(Seq, u64, usize, usize)> {
        let (mut seq, at) = array(self.b, at)?;
        let kind_at = seq.item(self.b, at)?;
        let (kind, at) = uint(self.b, kind_at)?;
        Ok((seq, kind, kind_at, at))
    }

    /// An array of items, at least one when `nonempty`; with `unique`, a
    /// set: written with tag 258 or without, no element twice. Returns
    /// where it ends and how many items it has.
    fn list(
        &mut self,
        at: usize,
        nonempty: bool,
        unique: bool,
        item: Item<'a, 'w>,
    ) -> Res<(usize, u64)> {
        let start = at;
        let at = if unique { self.set_tag(at)? } else { at };
        let (mut seq, mut at) = array(self.b, at)?;
        let mark = self.mark();
        let end = loop {
            match seq.next(self.b, at)? {
                Next::Item(p) => {
                    if unique {
                        self.remember(p)?;
                    }
                    at = item(self, p)?;
                }
                Next::Done(end) => break end,
            }
        };
        if nonempty && seq.count() == 0 {
            return Err(bad(EMPTY, start));
        }
        if unique {
            self.unique(mark, ELEMENT_TWICE)?;
        }
        Ok((end, seq.count()))
    }

    fn set_tag(&mut self, at: usize) -> Res<usize> {
        let h = head(self.b, at)?;
        match (h.major, h.arg) {
            (6, 258) => Ok(h.next),
            (6, _) => Err(bad(WRONG_TYPE, at)),
            _ => Ok(at),
        }
    }

    /// A map from keys to values, at least one entry when `nonempty`, no
    /// key twice.
    fn dict(
        &mut self,
        at: usize,
        nonempty: bool,
        key: Item<'a, 'w>,
        value: Item<'a, 'w>,
    ) -> Res<usize> {
        let start = at;
        let (mut seq, mut at) = map(self.b, at)?;
        let mark = self.mark();
        let end = loop {
            match seq.next(self.b, at)? {
                Next::Item(k) => {
                    self.remember(k)?;
                    let v = key(self, k)?;
                    at = value(self, v)?;
                }
                Next::Done(end) => break end,
            }
        };
        if nonempty && seq.count() == 0 {
            return Err(bad(EMPTY, start));
        }
        self.unique(mark, KEY_TWICE)?;
        Ok(end)
    }

    /// A map with small unsigned keys from `allowed` (a bit per key),
    /// none twice, each value read by `value`. Returns where it ends and
    /// the keys seen.
    fn record(
        &mut self,
        at: usize,
        allowed: u64,
        mut value: impl FnMut(&mut Self, u64, usize) -> Res<usize>,
    ) -> Res<(usize, u64)> {
        let (mut seq, mut at) = map(self.b, at)?;
        let mut seen = 0u64;
        loop {
            match seq.next(self.b, at)? {
                Next::Item(k) => {
                    let (key, v) = uint(self.b, k)?;
                    if key >= 64 || allowed >> key & 1 == 0 {
                        return Err(bad(UNKNOWN_FIELD, k));
                    }
                    if seen >> key & 1 == 1 {
                        return Err(bad(KEY_TWICE, k));
                    }
                    seen |= 1 << key;
                    at = value(self, key, v)?;
                }
                Next::Done(end) => return Ok((end, seen)),
            }
        }
    }

    // --- the body ------------------------------------------------------

    fn body(&mut self, at: usize, fields: &mut [Option<u16>; 23]) -> Res<usize> {
        let (end, seen) = self.record(at, BODY_KEYS, |g, key, v| {
            fields[key as usize] = Some(v as u16);
            match key {
                0 => {
                    let (end, n) = g.list(v, false, true, G::input)?;
                    if n == 0 {
                        return Err(bad(NO_INPUTS, v));
                    }
                    Ok(end)
                }
                1 => Ok(g.list(v, false, false, G::output)?.0),
                2 | 3 | 8 | 17 | 21 => g.coin(v),
                4 => Ok(g.list(v, true, true, G::certificate)?.0),
                5 => g.dict(v, true, G::reward_account, G::coin),
                7 | 11 => g.hash32(v),
                9 => g.multiasset(v, true),
                13 | 18 => Ok(g.list(v, true, true, G::input)?.0),
                14 => Ok(g.list(v, true, true, G::hash28)?.0),
                15 => g.uint_max(v, 1),
                16 => g.output_of(v, false),
                19 => g.dict(v, true, G::voter, G::votes),
                20 => Ok(g.list(v, true, true, G::proposal)?.0),
                _ => {
                    let (n, next) = uint(g.b, v)?;
                    if n == 0 {
                        return Err(bad(NOT_POSITIVE, v));
                    }
                    Ok(next)
                }
            }
        })?;
        if seen & 0b111 != 0b111 {
            return Err(bad(MISSING, at));
        }
        Ok(end)
    }

    fn input(&mut self, at: usize) -> Res<usize> {
        self.tuple(at, &[G::hash32, G::u16])
    }

    fn output(&mut self, at: usize) -> Res<usize> {
        self.output_of(at, true)
    }

    /// An output in either form; its address counts for the network of
    /// the review's dates when `counted`.
    fn output_of(&mut self, at: usize, counted: bool) -> Res<usize> {
        let b = self.b;
        if head(b, at)?.major == 5 {
            let (end, seen) = self.record(at, 0b1111, |g, key, v| match key {
                0 => g.address(v, counted),
                1 => g.value(v),
                2 => g.datum_option(v),
                _ => g.script_ref(v),
            })?;
            if seen & 0b11 != 0b11 {
                return Err(bad(MISSING, at));
            }
            Ok(end)
        } else {
            let (mut seq, a) = array(b, at)?;
            let p = seq.item(b, a)?;
            let a = self.address(p, counted)?;
            let p = seq.item(b, a)?;
            let a = self.value(p)?;
            match seq.next(b, a)? {
                Next::Done(end) => Ok(end),
                Next::Item(p) => {
                    let a = self.hash32(p)?;
                    seq.end(b, a)
                }
            }
        }
    }

    fn datum_option(&mut self, at: usize) -> Res<usize> {
        let (mut seq, kind, kind_at, at) = self.open_variant(at)?;
        let at = match kind {
            0 => self.fields(&mut seq, at, &[G::hash32])?,
            1 => self.fields(&mut seq, at, &[G::inline_datum])?,
            _ => return Err(bad(WRONG_TYPE, kind_at)),
        };
        seq.end(self.b, at)
    }

    fn value(&mut self, at: usize) -> Res<usize> {
        if head(self.b, at)?.major == 0 {
            return self.coin(at);
        }
        self.tuple(at, &[G::coin, G::output_assets])
    }

    fn output_assets(&mut self, at: usize) -> Res<usize> {
        self.multiasset(at, false)
    }

    /// A multi-asset map: of an output (quantities positive) or the mint
    /// (quantities 64-bit signed, not 0, at least one policy); no policy
    /// empty; small enough to compact.
    fn multiasset(&mut self, at: usize, mint: bool) -> Res<usize> {
        let b = self.b;
        let (mut seq, mut a) = map(b, at)?;
        let outer = self.mark();
        let mut names = 0u64;
        let end = loop {
            let p = match seq.next(b, a)? {
                Next::Item(p) => p,
                Next::Done(end) => break end,
            };
            self.remember(p)?;
            let inner_at = self.hash28(p)?;
            let (mut inner, mut n) = map(b, inner_at)?;
            let mark = self.mark();
            a = loop {
                let name = match inner.next(b, n)? {
                    Next::Item(name) => name,
                    Next::Done(end) => break end,
                };
                self.remember(name)?;
                let (r, q) = bytes(b, name)?;
                if r.len() > 32 {
                    return Err(bad(WRONG_LENGTH, name));
                }
                let (zero, next) = if mint {
                    let next = self.int64(q)?;
                    (int(b, q)?.0 == 0, next)
                } else {
                    let (v, next) = uint(b, q)?;
                    (v == 0, next)
                };
                if zero {
                    return Err(bad(ZERO_QUANTITY, q));
                }
                n = next;
                names += 1;
                if 44 * names + 28 * seq.count() > 65_535 {
                    return Err(bad(TOO_BIG, at));
                }
            };
            if inner.count() == 0 {
                return Err(bad(EMPTY_POLICY, inner_at));
            }
            self.unique(mark, KEY_TWICE)?;
        };
        if mint && seq.count() == 0 {
            return Err(bad(EMPTY, at));
        }
        self.unique(outer, KEY_TWICE)?;
        Ok(end)
    }

    // --- addresses -----------------------------------------------------

    fn address(&mut self, at: usize, counted: bool) -> Res<usize> {
        let (r, next) = bytes(self.b, at)?;
        let a = &self.b[r];
        let header = *a.first().ok_or(bad(WRONG_LENGTH, at))?;
        match header >> 4 {
            kind @ 0..=7 => {
                if header & 15 > 1 {
                    return Err(bad(NETWORK, at));
                }
                let length_ok = match kind {
                    0..=3 => a.len() == 57,
                    6 | 7 => a.len() == 29,
                    _ => {
                        if a.len() < 29 {
                            return Err(bad(WRONG_LENGTH, at));
                        }
                        pointer(&a[29..]).ok_or(bad(POINTER, at))?;
                        true
                    }
                };
                if !length_ok {
                    return Err(bad(WRONG_LENGTH, at));
                }
                if counted {
                    self.shelley = true;
                    self.testnet |= header & 15 != 1;
                }
            }
            8 => byron(a, at, &mut self.ws.frames)?,
            _ => return Err(bad(NOT_PAYMENT, at)),
        }
        Ok(next)
    }

    fn reward_account(&mut self, at: usize) -> Res<usize> {
        let (r, next) = bytes(self.b, at)?;
        let a = &self.b[r];
        if !(a.len() == 29 && matches!(a[0] >> 4, 14 | 15) && a[0] & 15 <= 1) {
            return Err(bad(REWARD_ACCOUNT, at));
        }
        Ok(next)
    }

    // --- datums and scripts ---------------------------------------------

    /// `24(bytes)`: where the bytes are, and where the item ends.
    fn embedded(&mut self, at: usize) -> Res<(Range<usize>, usize)> {
        let (t, p) = tag(self.b, at)?;
        if t != 24 {
            return Err(bad(NOT_TAG_24, at));
        }
        bytes(self.b, p)
    }

    fn inline_datum(&mut self, at: usize) -> Res<usize> {
        let (r, next) = self.embedded(at)?;
        let end = plutus_data(&self.b[..r.end], r.start, &mut self.ws.frames)?;
        if end != r.end {
            return Err(bad(NOT_ONE_ITEM, end));
        }
        Ok(next)
    }

    fn script_ref(&mut self, at: usize) -> Res<usize> {
        let (r, next) = self.embedded(at)?;
        let b = &self.b[..r.end];
        let (mut seq, p) = array(b, r.start)?;
        let kind_at = seq.item(b, p)?;
        let (kind, p) = uint(b, kind_at)?;
        let p = seq.item(b, p)?;
        let p = match kind {
            0 => native_script(b, p, &mut self.ws.frames)?,
            1..=3 => bytes(b, p)?.1,
            _ => return Err(bad(WRONG_TYPE, kind_at)),
        };
        let end = seq.end(b, p)?;
        if end != r.end {
            return Err(bad(NOT_ONE_ITEM, end));
        }
        Ok(next)
    }

    // --- certificates and governance --------------------------------------

    fn credential(&mut self, at: usize) -> Res<usize> {
        self.tuple(at, &[|g, a| g.uint_max(a, 1), G::hash28])
    }

    fn drep(&mut self, at: usize) -> Res<usize> {
        let (mut seq, kind, kind_at, at) = self.open_variant(at)?;
        let at = match kind {
            0 | 1 => self.fields(&mut seq, at, &[G::hash28])?,
            2 | 3 => at,
            _ => return Err(bad(WRONG_TYPE, kind_at)),
        };
        seq.end(self.b, at)
    }

    fn anchor(&mut self, at: usize) -> Res<usize> {
        self.tuple(at, &[G::text128, G::hash32])
    }

    fn maybe_anchor(&mut self, at: usize) -> Res<usize> {
        self.nullable(at, G::anchor)
    }

    fn unit_interval(&mut self, at: usize) -> Res<usize> {
        self.interval(at, true)
    }

    fn nonnegative_interval(&mut self, at: usize) -> Res<usize> {
        self.interval(at, false)
    }

    /// `30([numerator, denominator])`, the denominator positive, and the
    /// value at most 1 when `unit`.
    fn interval(&mut self, at: usize, unit: bool) -> Res<usize> {
        let (t, p) = tag(self.b, at)?;
        if t != 30 {
            return Err(bad(WRONG_TYPE, at));
        }
        let (mut seq, p) = array(self.b, p)?;
        let p = seq.item(self.b, p)?;
        let (num, p) = uint(self.b, p)?;
        let p = seq.item(self.b, p)?;
        let (den, p) = uint(self.b, p)?;
        if den == 0 || (unit && num > den) {
            return Err(bad(INTERVAL, at));
        }
        seq.end(self.b, p)
    }

    fn pool_owners(&mut self, at: usize) -> Res<usize> {
        Ok(self.list(at, false, true, G::hash28)?.0)
    }

    fn relays(&mut self, at: usize) -> Res<usize> {
        Ok(self.list(at, false, false, G::relay)?.0)
    }

    fn pool_metadata(&mut self, at: usize) -> Res<usize> {
        self.nullable(at, |g, a| g.tuple(a, &[G::text128, G::any_bytes]))
    }

    /// The 17 Conway certificates (kinds 0 to 4 and 7 to 18); kinds 5
    /// and 6, genesis delegation and moving instantaneous rewards, are
    /// refused.
    fn certificate(&mut self, at: usize) -> Res<usize> {
        let (mut seq, kind, kind_at, at) = self.open_variant(at)?;
        let items: &[Item<'a, 'w>] = match kind {
            0 | 1 => &[G::credential],
            2 => &[G::credential, G::hash28],
            3 => &[
                G::hash28,
                G::hash32,
                G::coin,
                G::coin,
                G::unit_interval,
                G::reward_account,
                G::pool_owners,
                G::relays,
                G::pool_metadata,
            ],
            4 => &[G::hash28, G::coin],
            7 | 8 | 17 => &[G::credential, G::coin],
            9 => &[G::credential, G::drep],
            10 => &[G::credential, G::hash28, G::drep],
            11 => &[G::credential, G::hash28, G::coin],
            12 => &[G::credential, G::drep, G::coin],
            13 => &[G::credential, G::hash28, G::drep, G::coin],
            14 => &[G::credential, G::credential],
            15 | 18 => &[G::credential, G::maybe_anchor],
            16 => &[G::credential, G::coin, G::maybe_anchor],
            _ => return Err(bad(CERT_KIND, kind_at)),
        };
        let at = self.fields(&mut seq, at, items)?;
        seq.end(self.b, at)
    }

    fn maybe_port(&mut self, at: usize) -> Res<usize> {
        self.nullable(at, G::u16)
    }

    fn relay(&mut self, at: usize) -> Res<usize> {
        let (mut seq, kind, kind_at, at) = self.open_variant(at)?;
        let items: &[Item<'a, 'w>] = match kind {
            0 => &[
                G::maybe_port,
                |g, a| g.nullable(a, |g, a| g.hash(a, 4)),
                |g, a| g.nullable(a, |g, a| g.hash(a, 16)),
            ],
            1 => &[G::maybe_port, G::text128],
            2 => &[G::text128],
            _ => return Err(bad(WRONG_TYPE, kind_at)),
        };
        let at = self.fields(&mut seq, at, items)?;
        seq.end(self.b, at)
    }

    fn voter(&mut self, at: usize) -> Res<usize> {
        self.tuple(at, &[|g, a| g.uint_max(a, 4), G::hash28])
    }

    fn votes(&mut self, at: usize) -> Res<usize> {
        self.dict(at, true, G::action_id, |g, a| {
            g.tuple(a, &[|g, a| g.uint_max(a, 2), G::maybe_anchor])
        })
    }

    fn action_id(&mut self, at: usize) -> Res<usize> {
        self.tuple(at, &[G::hash32, G::u16])
    }

    fn maybe_action_id(&mut self, at: usize) -> Res<usize> {
        self.nullable(at, G::action_id)
    }

    fn maybe_hash28(&mut self, at: usize) -> Res<usize> {
        self.nullable(at, G::hash28)
    }

    fn proposal(&mut self, at: usize) -> Res<usize> {
        self.tuple(at, &[G::coin, G::reward_account, G::action, G::anchor])
    }

    fn action(&mut self, at: usize) -> Res<usize> {
        let (mut seq, kind, kind_at, at) = self.open_variant(at)?;
        let items: &[Item<'a, 'w>] = match kind {
            0 => &[G::maybe_action_id, G::parameters, G::maybe_hash28],
            1 => &[G::maybe_action_id, |g, a| {
                g.tuple(a, &[|g, a| g.uint_max(a, 12), G::u32])
            }],
            2 => &[
                |g, a| g.dict(a, false, G::reward_account, G::coin),
                G::maybe_hash28,
            ],
            3 => &[G::maybe_action_id],
            4 => &[
                G::maybe_action_id,
                |g, a| Ok(g.list(a, false, true, G::credential)?.0),
                |g, a| g.dict(a, false, G::credential, G::coin),
                G::unit_interval,
            ],
            5 => &[G::maybe_action_id, |g, a| {
                g.tuple(a, &[G::anchor, G::maybe_hash28])
            }],
            6 => &[],
            _ => return Err(bad(ACTION_KIND, kind_at)),
        };
        let at = self.fields(&mut seq, at, items)?;
        seq.end(self.b, at)
    }

    fn parameters(&mut self, at: usize) -> Res<usize> {
        let (end, _) = self.record(at, PARAMETER_KEYS, |g, key, v| match key {
            0 | 1 | 5 | 6 | 16 | 17 | 30 | 31 => g.coin(v),
            2 | 3 | 7 | 22 | 28 | 29 | 32 => g.u32(v),
            4 | 8 | 23 | 24 | 27 => g.u16(v),
            9 | 33 => g.nonnegative_interval(v),
            10 | 11 => g.unit_interval(v),
            18 => g.cost_models(v),
            19 => g.tuple(v, &[G::nonnegative_interval, G::nonnegative_interval]),
            20 | 21 => g.tuple(v, &[G::step, G::step]),
            25 => g.intervals(v, 5),
            _ => g.intervals(v, 10),
        })?;
        Ok(end)
    }

    /// Cost models: keys 0 to 255, none twice, found with a bit per key
    /// (no sort: the keys are integers by value, the comparator's
    /// equality); each value a list of 64-bit integers.
    fn cost_models(&mut self, at: usize) -> Res<usize> {
        let (mut seq, mut at) = map(self.b, at)?;
        let mut seen = [0u64; 4];
        loop {
            match seq.next(self.b, at)? {
                Next::Item(k) => {
                    let (key, v) = uint(self.b, k)?;
                    if key > 255 {
                        return Err(bad(OUT_OF_RANGE, k));
                    }
                    let (word, bit) = ((key / 64) as usize, key % 64);
                    if seen[word] >> bit & 1 == 1 {
                        return Err(bad(KEY_TWICE, k));
                    }
                    seen[word] |= 1 << bit;
                    at = self.list(v, false, false, G::int64)?.0;
                }
                Next::Done(end) => return Ok(end),
            }
        }
    }

    fn step(&mut self, at: usize) -> Res<usize> {
        self.uint_max(at, i64::MAX as u64)
    }

    fn intervals(&mut self, at: usize, n: u64) -> Res<usize> {
        let (end, count) = self.list(at, false, false, G::unit_interval)?;
        if count != n {
            return Err(bad(WRONG_COUNT, at));
        }
        Ok(end)
    }

    // --- read for shape only ---------------------------------------------

    /// The witness set: keys 0 to 7, none twice, each value a list (tag
    /// 258 allowed) or, for redeemers, a list or a map, of well-formed
    /// items.
    fn witness_set(&mut self, at: usize) -> Res<usize> {
        let (end, _) = self.record(at, 0xff, |g, key, v| {
            let p = g.set_tag(v)?;
            let major = head(g.b, p)?.major;
            if major != 4 && !(key == 5 && major == 5 && p == v) {
                return Err(bad(WRONG_TYPE, v));
            }
            skip(g.b, v, &mut g.ws.frames)
        })?;
        Ok(end)
    }

    /// The auxiliary data: a map, a list of two of either length (the
    /// ledger reads either, `TxAuxData.hs`), or tag 259 around a map, of
    /// well-formed items.
    fn auxiliary_data(&mut self, at: usize) -> Res<usize> {
        let h = head(self.b, at)?;
        match h.major {
            5 => skip(self.b, at, &mut self.ws.frames),
            4 => {
                let (mut seq, mut p) = array(self.b, at)?;
                for _ in 0..2 {
                    let item = seq.item(self.b, p)?;
                    p = skip(self.b, item, &mut self.ws.frames)?;
                }
                seq.end(self.b, p)
            }
            6 if h.arg == 259 && head(self.b, h.next)?.major == 5 => {
                skip(self.b, at, &mut self.ws.frames)
            }
            _ => Err(bad(WRONG_TYPE, at)),
        }
    }
}

/// The three variable-length integers of a pointer address: shortest
/// form, at most 32, 16 and 16 bits, nothing after.
fn pointer(mut rest: &[u8]) -> Option<()> {
    for max in [u64::from(u32::MAX), 0xffff, 0xffff] {
        if rest.first() == Some(&0x80) {
            return None;
        }
        let mut v = 0u64;
        loop {
            let (&x, tail) = rest.split_first()?;
            rest = tail;
            v = v.checked_mul(128)? | u64::from(x & 0x7f);
            if v > max {
                return None;
            }
            if x & 0x80 == 0 {
                break;
            }
        }
    }
    rest.is_empty().then_some(())
}

/// A Byron address: at most 128 bytes, canonical `[24(bytes), crc]`, the
/// checksum right, the payload `[root, attributes, type]`.
fn byron(a: &[u8], at: usize, frames: &mut [Frame]) -> Res<()> {
    if a.len() > crate::text::BASE58_MAX_INPUT {
        return Err(bad(BYRON_LONG, at));
    }
    let form = bad(BYRON_FORM, at);
    if a.get(..3) != Some(&[0x82, 0xd8, 0x18][..]) {
        return Err(form);
    }
    let (len, start) = match *a.get(3).ok_or(form)? {
        h @ 0x40..=0x57 => (usize::from(h - 0x40), 4),
        0x58 => (usize::from(*a.get(4).ok_or(form)?), 5),
        _ => return Err(form),
    };
    if start == 5 && len < 24 {
        return Err(form);
    }
    let payload = a.get(start..start + len).ok_or(form)?;
    let crc_at = start + len;
    let h = head(a, crc_at).map_err(|_| form)?;
    let canonical = match h.next - crc_at {
        1 => h.arg < 24,
        2 => (24..256).contains(&h.arg),
        3 => (256..65_536).contains(&h.arg),
        5 => (65_536..=0xffff_ffff).contains(&h.arg),
        _ => false,
    };
    if h.major != 0 || !canonical || h.next != a.len() {
        return Err(form);
    }
    if u64::from(crate::text::crc32(payload)) != h.arg {
        return Err(bad(BYRON_CRC, at));
    }
    let shape = (|| -> Res<bool> {
        let (mut seq, p) = array(payload, 0)?;
        let p = seq.item(payload, p)?;
        let (root, p) = bytes(payload, p)?;
        let p = seq.item(payload, p)?;
        let attributes = head(payload, p)?.major == 5;
        let p = skip(payload, p, frames)?;
        let p = seq.item(payload, p)?;
        let (_, p) = uint(payload, p)?;
        let p = seq.end(payload, p)?;
        Ok(root.len() == 28 && attributes && p == payload.len())
    })();
    match shape {
        Ok(true) => Ok(()),
        _ => Err(form),
    }
}

/// Frame kind of a `102([constructor, fields])` Plutus constructor.
const CONSTR: u8 = 2;

/// Walk one Plutus data item as `plutus-core` decodes it, within `b`, and
/// return where it ends: integers, big integers (tag 2 or 3 around bytes),
/// byte strings, lists, maps, and constructors (tags 121 to 127, 1280 to
/// 1400, and 102); byte string chunks at most 64 bytes.
pub(crate) fn plutus_data(b: &[u8], mut at: usize, frames: &mut [Frame]) -> Res<usize> {
    // What the next item must be.
    const ANY: u8 = 0;
    const INDEX: u8 = 1;
    const FIELDS: u8 = 2;
    let mut depth = 0;
    loop {
        let mut expect = ANY;
        if depth > 0 && frames[depth - 1].kind == CONSTR {
            let f = &mut frames[depth - 1];
            expect = if f.state == 0 { INDEX } else { FIELDS };
            f.state += 1;
        }
        take(frames, depth);
        let h = head(b, at)?;
        match (expect, h.major) {
            (INDEX, 0) | (ANY, 0 | 1) => at = h.next,
            (FIELDS, 4) | (ANY, 4 | 5) => {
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
            (ANY, 2) => at = plutus_bytes(b, at)?,
            (ANY, 6) => match h.arg {
                2 | 3 => {
                    if head(b, h.next)?.major != 2 {
                        return Err(bad(PLUTUS_DATA, h.next));
                    }
                    at = plutus_bytes(b, h.next)?;
                }
                121..=127 | 1280..=1400 => {
                    if head(b, h.next)?.major != 4 {
                        return Err(bad(PLUTUS_DATA, h.next));
                    }
                    // The fields list is one more item, read as data.
                    let frame = Frame {
                        left: 1,
                        kind: ARRAY,
                        ..NO_FRAME
                    };
                    push(frames, &mut depth, frame, at)?;
                    at = h.next;
                }
                102 => {
                    let l = head(b, h.next)?;
                    if l.major != 4 || (!l.indefinite && l.arg != 2) {
                        return Err(bad(PLUTUS_DATA, h.next));
                    }
                    let frame = Frame {
                        left: 2,
                        indefinite: l.indefinite,
                        kind: CONSTR,
                        ..NO_FRAME
                    };
                    push(frames, &mut depth, frame, at)?;
                    at = l.next;
                }
                _ => return Err(bad(PLUTUS_DATA, at)),
            },
            _ => return Err(bad(PLUTUS_DATA, at)),
        }
        // Close what this item completes.
        loop {
            if depth == 0 {
                return Ok(at);
            }
            let f = frames[depth - 1];
            let done = if f.indefinite {
                match b.get(at) {
                    None => return Err(bad(ENDS_EARLY, at)),
                    Some(0xff) => {
                        if f.value || (f.kind == CONSTR && f.state != 2) {
                            return Err(bad(PLUTUS_DATA, at));
                        }
                        at += 1;
                        true
                    }
                    Some(_) => false,
                }
            } else {
                f.left == 0
            };
            if done {
                depth -= 1;
                continue;
            }
            if f.kind == CONSTR && f.state >= 2 {
                return Err(bad(PLUTUS_DATA, at));
            }
            break;
        }
    }
}

/// A Plutus byte string: definite, or indefinite in chunks, each at most
/// 64 bytes.
fn plutus_bytes(b: &[u8], at: usize) -> Res<usize> {
    let h = head(b, at)?;
    if h.indefinite {
        return chunks(b, h.next, 2, 64);
    }
    if h.arg > 64 {
        return Err(bad(BYTES_OVER_64, at));
    }
    Ok(span(b, h.next, h.arg, at)?.end)
}

/// Frame kinds of the native script walk.
const SCRIPTS: u8 = 3;
const SCRIPT_END: u8 = 4;

/// Walk one native script within `b` and return where it ends: a key
/// hash (0), all (1) or any (2) of a list, n of a list (3), or a slot
/// bound (4, 5).
pub(crate) fn native_script(b: &[u8], mut at: usize, frames: &mut [Frame]) -> Res<usize> {
    let script = |e: Refusal| match e {
        Refusal::Malformed { at, .. } => bad(NATIVE_SCRIPT, at),
        e => e,
    };
    let mut depth = 0;
    loop {
        take(frames, depth);
        let (mut seq, p) = array(b, at).map_err(script)?;
        let kind_at = seq.item(b, p).map_err(script)?;
        let (kind, p) = uint(b, kind_at).map_err(script)?;
        match kind {
            0 => {
                let p = seq.item(b, p).map_err(script)?;
                let (r, p) = bytes(b, p).map_err(script)?;
                if r.len() != 28 {
                    return Err(bad(NATIVE_SCRIPT, p));
                }
                at = seq.end(b, p).map_err(script)?;
            }
            4 | 5 => {
                let p = seq.item(b, p).map_err(script)?;
                let (_, p) = uint(b, p).map_err(script)?;
                at = seq.end(b, p).map_err(script)?;
            }
            1..=3 => {
                let mut p = seq.item(b, p).map_err(script)?;
                if kind == 3 {
                    let (v, next) = int(b, p).map_err(script)?;
                    if v < i128::from(i64::MIN) || v > i128::from(i64::MAX) {
                        return Err(bad(OUT_OF_RANGE, p));
                    }
                    p = seq.item(b, next).map_err(script)?;
                }
                // After the list, the script's own array must end.
                let end = Frame {
                    kind: SCRIPT_END,
                    indefinite: seq.remaining().is_none(),
                    left: seq.remaining().unwrap_or(0) as u32,
                    ..NO_FRAME
                };
                push(frames, &mut depth, end, at)?;
                let h = head(b, p)?;
                if h.major != 4 || h.arg > b.len() as u64 {
                    return Err(bad(NATIVE_SCRIPT, p));
                }
                let list = Frame {
                    left: h.arg as u32,
                    indefinite: h.indefinite,
                    kind: SCRIPTS,
                    ..NO_FRAME
                };
                push(frames, &mut depth, list, p)?;
                at = h.next;
            }
            _ => return Err(bad(NATIVE_SCRIPT, kind_at)),
        }
        // Close finished lists, and the scripts they end.
        loop {
            if depth == 0 {
                return Ok(at);
            }
            let f = frames[depth - 1];
            if f.kind == SCRIPT_END {
                if f.indefinite {
                    if b.get(at) != Some(&0xff) {
                        return Err(bad(NATIVE_SCRIPT, at));
                    }
                    at += 1;
                } else if f.left != 0 {
                    return Err(bad(NATIVE_SCRIPT, at));
                }
                depth -= 1;
                continue;
            }
            let done = if f.indefinite {
                match b.get(at) {
                    None => return Err(bad(ENDS_EARLY, at)),
                    Some(0xff) => {
                        at += 1;
                        true
                    }
                    Some(_) => false,
                }
            } else {
                f.left == 0
            };
            if done {
                depth -= 1;
                continue;
            }
            break;
        }
    }
}
