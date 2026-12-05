//! The review pass: write a checked transaction's review, field by field
//! in review order, to a sink. The transaction is known to be well
//! formed, so reading it here cannot fail; only the sink can be full.

use crate::cbor::{array, bytes, head, int, map, order, tag, uint, Next, Res, Seq};
use crate::stream::{Checked, Full, Network, Sink, Workspace};
use crate::text::{ada, base58, bech32, decimal, hex, json_ascii, put, signed, utc};
use core::ops::Range;

/// A read that cannot fail on a checked transaction; if it ever did, the
/// review stops rather than show something wrong.
fn sure<T>(r: Res<T>) -> Result<T, Full> {
    r.map_err(|_| Full)
}

pub(crate) fn write<S: Sink>(
    b: &[u8],
    checked: &Checked,
    ws: &mut Workspace,
    sink: &mut S,
    tx_id: Option<&[u8; 32]>,
) -> Result<(), Full> {
    let mut w = W { b, ws, sink };
    let field = |k: usize| checked.fields[k].map(usize::from);
    w.text("{\"era\":\"conway\"")?;
    if let Some(at) = field(15) {
        let (n, _) = sure(uint(b, at))?;
        w.text(if n == 1 {
            ",\"network\":\"mainnet\""
        } else {
            ",\"network\":\"testnet\""
        })?;
    }
    w.text(",\"fee\":\"")?;
    let fee = field(2).map_or(Ok(0), |at| sure(uint(b, at)).map(|r| r.0))?;
    ada(w.sink, fee)?;
    w.text("\"")?;
    for (key, name) in [(8, "valid_from"), (3, "valid_until")] {
        if let Some(at) = field(key) {
            let (slot, _) = sure(uint(b, at))?;
            put(w.sink, format_args!(",\"{name}\":\""))?;
            w.validity(slot, checked.network)?;
            w.text("\"")?;
        }
    }
    w.text(",\"inputs\":")?;
    w.inputs(field(0))?;
    w.text(",\"outputs\":[")?;
    if let Some(at) = field(1) {
        let (mut seq, mut p) = sure(array(b, at))?;
        let mut first = true;
        while let Next::Item(o) = sure(seq.next(b, p))? {
            if !first {
                w.text(",")?;
            }
            first = false;
            p = w.output(o)?;
        }
    }
    w.text("]")?;
    if let Some(at) = field(9) {
        w.text(",\"mint\":")?;
        w.assets(at, true)?;
    }
    if let Some(at) = field(5) {
        w.text(",\"withdrawals\":")?;
        w.withdrawals(at)?;
    }
    if let Some(at) = field(4) {
        w.text(",\"certificates\":[")?;
        let (mut seq, mut p) = sure(w.set(at))?;
        let mut first = true;
        while let Next::Item(c) = sure(seq.next(b, p))? {
            w.text(if first { "\"Conway\"" } else { ",\"Conway\"" })?;
            first = false;
            p = sure(crate::cbor::skip(b, c, &mut w.ws.frames))?;
        }
        w.text("]")?;
    }
    for (key, name) in [(13, "collateral"), (18, "reference_inputs")] {
        if let Some(at) = field(key) {
            put(w.sink, format_args!(",\"{name}\":"))?;
            w.inputs(Some(at))?;
        }
    }
    if let Some(at) = field(14) {
        w.text(",\"required_signers\":[")?;
        let (mut seq, mut p) = sure(w.set(at))?;
        let mut first = true;
        while let Next::Item(h) = sure(seq.next(b, p))? {
            let (r, next) = sure(bytes(b, h))?;
            w.text(if first { "\"" } else { ",\"" })?;
            first = false;
            hex(w.sink, &b[r])?;
            w.text("\"")?;
            p = next;
        }
        w.text("]")?;
    }
    if let Some(id) = tx_id {
        w.text(",\"tx_id\":\"")?;
        hex(w.sink, id)?;
        w.text("\"")?;
    }
    w.text("}")
}

struct W<'a, 'w, 's, S: Sink> {
    b: &'a [u8],
    ws: &'w mut Workspace,
    sink: &'s mut S,
}

impl<S: Sink> W<'_, '_, '_, S> {
    fn text(&mut self, t: &str) -> Result<(), Full> {
        self.sink.write(t)
    }

    /// A set's array, past tag 258 when it has one.
    fn set(&self, at: usize) -> Res<(Seq, usize)> {
        let h = head(self.b, at)?;
        let at = if h.major == 6 { h.next } else { at };
        array(self.b, at)
    }

    /// `slot N`, or the slot's time on mainnet as `<UTC> (slot N)`: when
    /// some output pays to a Shelley address and all such to mainnet, the
    /// slot is a Shelley-era one, and its time fits 64-bit Unix seconds.
    fn validity(&mut self, slot: u64, network: Option<Network>) -> Result<(), Full> {
        const SHELLEY_START_SLOT: u64 = 4_492_800;
        const UNIX_AT_SLOT_ZERO: u64 = 1_591_566_291;
        match slot.checked_add(UNIX_AT_SLOT_ZERO) {
            Some(secs) if network == Some(Network::Mainnet) && slot >= SHELLEY_START_SLOT => {
                utc(self.sink, secs)?;
                put(self.sink, format_args!(" (slot {slot})"))
            }
            _ => put(self.sink, format_args!("slot {slot}")),
        }
    }

    /// `["<id hex>#<index>", ...]`, in transaction order.
    fn inputs(&mut self, at: Option<usize>) -> Result<(), Full> {
        self.text("[")?;
        if let Some(at) = at {
            let b = self.b;
            let (mut seq, mut p) = sure(self.set(at))?;
            let mut first = true;
            while let Next::Item(i) = sure(seq.next(b, p))? {
                let (mut pair, q) = sure(array(b, i))?;
                let q = sure(pair.item(b, q))?;
                let (id, q) = sure(bytes(b, q))?;
                let q = sure(pair.item(b, q))?;
                let (index, q) = sure(uint(b, q))?;
                p = sure(pair.end(b, q))?;
                self.text(if first { "\"" } else { ",\"" })?;
                first = false;
                hex(self.sink, &b[id])?;
                self.text("#")?;
                decimal(self.sink, index)?;
                self.text("\"")?;
            }
        }
        self.text("]")
    }

    /// One output's object; returns where the output ends.
    fn output(&mut self, at: usize) -> Result<usize, Full> {
        let b = self.b;
        let mut address = 0..0;
        let mut value = 0;
        let mut datum_hash = None;
        let mut inline = None;
        let mut script = false;
        let end;
        if sure(head(b, at))?.major == 5 {
            let (mut seq, mut p) = sure(map(b, at))?;
            loop {
                match sure(seq.next(b, p))? {
                    Next::Done(e) => {
                        end = e;
                        break;
                    }
                    Next::Item(k) => {
                        let (key, v) = sure(uint(b, k))?;
                        p = sure(crate::cbor::skip(b, v, &mut self.ws.frames))?;
                        match key {
                            0 => address = sure(bytes(b, v))?.0,
                            1 => value = v,
                            2 => {
                                let (mut d, q) = sure(array(b, v))?;
                                let q = sure(d.item(b, q))?;
                                let (kind, q) = sure(uint(b, q))?;
                                let q = sure(d.item(b, q))?;
                                if kind == 0 {
                                    datum_hash = Some(sure(bytes(b, q))?.0);
                                } else {
                                    let (_, q) = sure(tag(b, q))?;
                                    inline = Some(sure(bytes(b, q))?.0);
                                }
                            }
                            _ => script = true,
                        }
                    }
                }
            }
        } else {
            let (mut seq, p) = sure(array(b, at))?;
            let p = sure(seq.item(b, p))?;
            let (a, p) = sure(bytes(b, p))?;
            address = a;
            let p = sure(seq.item(b, p))?;
            value = p;
            let p = sure(crate::cbor::skip(b, p, &mut self.ws.frames))?;
            end = match sure(seq.next(b, p))? {
                Next::Done(e) => e,
                Next::Item(h) => {
                    let (r, q) = sure(bytes(b, h))?;
                    datum_hash = Some(r);
                    sure(seq.end(b, q))?
                }
            };
        }
        self.text("{\"address\":\"")?;
        self.address(address)?;
        self.text("\",\"ada\":\"")?;
        let assets = if sure(head(b, value))?.major == 0 {
            ada(self.sink, sure(uint(b, value))?.0)?;
            None
        } else {
            let (mut pair, q) = sure(array(b, value))?;
            let q = sure(pair.item(b, q))?;
            let (coin, q) = sure(uint(b, q))?;
            ada(self.sink, coin)?;
            Some(sure(pair.item(b, q))?)
        };
        self.text("\"")?;
        if let Some(m) = assets {
            let h = sure(head(b, m))?;
            // Shown only when some policy is there, as today.
            if h.arg > 0 || (h.indefinite && b.get(h.next) != Some(&0xff)) {
                self.text(",\"assets\":")?;
                self.assets(m, false)?;
            }
        }
        if let Some(r) = datum_hash {
            self.text(",\"datum_hash\":\"")?;
            hex(self.sink, &b[r])?;
            self.text("\"")?;
        } else if let Some(r) = inline {
            self.text(",\"inline_datum\":\"")?;
            hex(self.sink, &b[r])?;
            self.text("\"")?;
        }
        if script {
            self.text(",\"reference_script\":\"present\"")?;
        }
        self.text("}")?;
        Ok(end)
    }

    /// Bech32 for a Shelley address, base58 for a Byron one.
    fn address(&mut self, r: Range<usize>) -> Result<(), Full> {
        let a = &self.b[r];
        match a.first() {
            Some(h) if h >> 4 == 8 => base58(self.sink, a),
            Some(h) => bech32(self.sink, if h & 15 == 1 { "addr" } else { "addr_test" }, a),
            None => Err(Full),
        }
    }

    /// Positions of the keys of the map at `at`, sorted by value, pushed
    /// on the key table; returns the table's mark.
    fn sorted_keys(&mut self, at: usize) -> Result<usize, Full> {
        let b = self.b;
        let mark = self.ws.top;
        let (mut seq, mut p) = sure(map(b, at))?;
        while let Next::Item(k) = sure(seq.next(b, p))? {
            *self.ws.keys.get_mut(self.ws.top).ok_or(Full)? = k as u16;
            self.ws.top += 1;
            let v = sure(crate::cbor::skip(b, k, &mut self.ws.frames))?;
            p = sure(crate::cbor::skip(b, v, &mut self.ws.frames))?;
        }
        crate::sort::heapsort(&mut self.ws.keys[mark..self.ws.top], |&x, &y| {
            order(b, usize::from(x), usize::from(y)).is_lt()
        });
        Ok(mark)
    }

    /// `{policy hex: {name: quantity}}`, policies and names in byte order.
    fn assets(&mut self, at: usize, mint: bool) -> Result<(), Full> {
        let b = self.b;
        let policies = self.sorted_keys(at)?;
        let end = self.ws.top;
        self.text("{")?;
        for i in policies..end {
            let p = usize::from(self.ws.keys[i]);
            let (policy, inner) = sure(bytes(b, p))?;
            self.text(if i == policies { "\"" } else { ",\"" })?;
            hex(self.sink, &b[policy])?;
            self.text("\":{")?;
            let names = self.sorted_keys(inner)?;
            for j in names..self.ws.top {
                let n = usize::from(self.ws.keys[j]);
                let (name, q) = sure(bytes(b, n))?;
                self.text(if j == names { "\"" } else { ",\"" })?;
                let name = &b[name];
                if !name.is_empty() && name.iter().all(|c| (b' '..=b'~').contains(c)) {
                    json_ascii(self.sink, name)?;
                    self.text(" (")?;
                    hex(self.sink, name)?;
                    self.text(")")?;
                } else {
                    hex(self.sink, name)?;
                }
                self.text("\":\"")?;
                if mint {
                    // Checked: within 64-bit signed.
                    let (v, _) = sure(int(b, q))?;
                    signed(self.sink, v as i64)?;
                } else {
                    decimal(self.sink, sure(uint(b, q))?.0)?;
                }
                self.text("\"")?;
            }
            self.ws.top = names;
            self.text("}")?;
        }
        self.ws.top = policies;
        self.text("}")
    }

    /// `{reward account bech32: ADA}`, accounts in byte order.
    fn withdrawals(&mut self, at: usize) -> Result<(), Full> {
        let b = self.b;
        let mark = self.sorted_keys(at)?;
        self.text("{")?;
        for i in mark..self.ws.top {
            let k = usize::from(self.ws.keys[i]);
            let (account, v) = sure(bytes(b, k))?;
            let account = &b[account];
            self.text(if i == mark { "\"" } else { ",\"" })?;
            let hrp = if account[0] & 15 == 1 {
                "stake"
            } else {
                "stake_test"
            };
            bech32(self.sink, hrp, account)?;
            self.text("\":\"")?;
            ada(self.sink, sure(uint(b, v))?.0)?;
            self.text("\"")?;
        }
        self.ws.top = mark;
        self.text("}")
    }
}
