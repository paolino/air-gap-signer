//! Writing review text to a sink without allocating: hex, bech32, base58,
//! amounts, dates and JSON strings.

use crate::stream::{Full, Sink};
use core::fmt;

/// `core::fmt` over a sink, remembering a full sink.
pub(crate) struct Fmt<'a, S: Sink> {
    sink: &'a mut S,
    full: bool,
}

impl<S: Sink> fmt::Write for Fmt<'_, S> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.sink.write(s).map_err(|Full| {
            self.full = true;
            fmt::Error
        })
    }
}

/// Write formatted text: `put(sink, format_args!(...))`.
pub(crate) fn put<S: Sink>(sink: &mut S, args: fmt::Arguments<'_>) -> Result<(), Full> {
    let mut w = Fmt { sink, full: false };
    match fmt::write(&mut w, args) {
        Ok(()) => Ok(()),
        Err(_) => Err(Full),
    }
}

const HEX: &[u8; 16] = b"0123456789abcdef";

/// Lower-case hex of `bytes`.
pub(crate) fn hex<S: Sink>(sink: &mut S, bytes: &[u8]) -> Result<(), Full> {
    let mut buf = [0u8; 128];
    for chunk in bytes.chunks(64) {
        for (i, &x) in chunk.iter().enumerate() {
            buf[2 * i] = HEX[usize::from(x >> 4)];
            buf[2 * i + 1] = HEX[usize::from(x & 15)];
        }
        sink.write(ascii(&buf[..2 * chunk.len()]))?;
    }
    Ok(())
}

/// Text that is ASCII by construction.
fn ascii(bytes: &[u8]) -> &str {
    core::str::from_utf8(bytes).unwrap_or("?")
}

/// The decimal digits of `v`, at least `width` of them, zero-padded: no
/// `core::fmt`, whose machinery costs the Pi's sandbox fuel per item.
fn digits<S: Sink>(sink: &mut S, mut v: u64, width: usize) -> Result<(), Full> {
    let mut buf = [b'0'; 20];
    let mut i = buf.len();
    while v > 0 || buf.len() - i < width.max(1) {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    sink.write(ascii(&buf[i..]))
}

/// An unsigned integer in decimal.
pub(crate) fn decimal<S: Sink>(sink: &mut S, v: u64) -> Result<(), Full> {
    digits(sink, v, 1)
}

/// A signed integer in decimal.
pub(crate) fn signed<S: Sink>(sink: &mut S, v: i64) -> Result<(), Full> {
    if v < 0 {
        sink.write("-")?;
    }
    digits(sink, v.unsigned_abs(), 1)
}

/// Lovelace as ADA with six decimals: `1.500000 ADA`.
pub(crate) fn ada<S: Sink>(sink: &mut S, lovelace: u64) -> Result<(), Full> {
    digits(sink, lovelace / 1_000_000, 1)?;
    sink.write(".")?;
    digits(sink, lovelace % 1_000_000, 6)?;
    sink.write(" ADA")
}

const BECH32: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";

fn polymod_step(chk: u32, v: u8) -> u32 {
    const GEN: [u32; 5] = [
        0x3b6a_57b2,
        0x2650_8e6d,
        0x1ea1_19fa,
        0x3d42_33dd,
        0x2a14_62b3,
    ];
    let top = chk >> 25;
    let mut chk = (chk & 0x01ff_ffff) << 5 ^ u32::from(v);
    for (i, g) in GEN.iter().enumerate() {
        if top >> i & 1 == 1 {
            chk ^= g;
        }
    }
    chk
}

/// The 5-bit groups of `data`, the last one padded with zeros.
fn groups(data: &[u8], mut f: impl FnMut(u8)) {
    let (mut acc, mut bits) = (0u32, 0u32);
    for &x in data {
        acc = acc << 8 | u32::from(x);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            f((acc >> bits & 31) as u8);
        }
    }
    if bits > 0 {
        f((acc << (5 - bits) & 31) as u8);
    }
}

/// Bech32 (not bech32m) of `data` with prefix `hrp`, as pallas writes
/// addresses: no length limit.
pub(crate) fn bech32<S: Sink>(sink: &mut S, hrp: &str, data: &[u8]) -> Result<(), Full> {
    let mut chk = 1u32;
    for c in hrp.bytes() {
        chk = polymod_step(chk, c >> 5);
    }
    chk = polymod_step(chk, 0);
    for c in hrp.bytes() {
        chk = polymod_step(chk, c & 31);
    }
    groups(data, |g| chk = polymod_step(chk, g));
    for _ in 0..6 {
        chk = polymod_step(chk, 0);
    }
    chk ^= 1;
    sink.write(hrp)?;
    sink.write("1")?;
    let mut buf = [0u8; 64];
    let mut n = 0;
    let mut result = Ok(());
    groups(data, |g| {
        buf[n] = BECH32[usize::from(g)];
        n += 1;
        if n == buf.len() {
            if result.is_ok() {
                result = sink.write(ascii(&buf));
            }
            n = 0;
        }
    });
    result?;
    for i in 0..6 {
        buf[n] = BECH32[(chk >> (5 * (5 - i)) & 31) as usize];
        n += 1;
        if n == buf.len() {
            sink.write(ascii(&buf))?;
            n = 0;
        }
    }
    sink.write(ascii(&buf[..n]))
}

const BASE58: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// The longest input `base58` takes: the Byron address bound.
pub(crate) const BASE58_MAX_INPUT: usize = 128;

/// Base58 (Bitcoin alphabet) of at most [`BASE58_MAX_INPUT`] bytes, in
/// 32-bit limbs of five base-58 digits, three input bytes at a time.
pub(crate) fn base58<S: Sink>(sink: &mut S, data: &[u8]) -> Result<(), Full> {
    const LIMB: u64 = 58 * 58 * 58 * 58 * 58;
    // 128 bytes are at most 175 digits: 35 limbs.
    let mut limbs = [0u32; 36];
    let mut used = 0;
    let data = &data[..data.len().min(BASE58_MAX_INPUT)];
    let zeros = data.iter().take_while(|&&x| x == 0).count();
    let first = data.len() % 3;
    let mut add = |group: &[u8]| {
        let mut carry = group.iter().fold(0u64, |v, &x| v << 8 | u64::from(x));
        let scale = 1u64 << (8 * group.len());
        for limb in &mut limbs[..used] {
            let v = u64::from(*limb) * scale + carry;
            *limb = (v % LIMB) as u32;
            carry = v / LIMB;
        }
        while carry > 0 {
            limbs[used] = (carry % LIMB) as u32;
            carry /= LIMB;
            used += 1;
        }
    };
    if first > 0 {
        add(&data[..first]);
    }
    for group in data[first..].chunks(3) {
        add(group);
    }
    let mut digits = [0u8; 180];
    let mut n = 0;
    for _ in 0..zeros {
        digits[n] = b'1';
        n += 1;
    }
    for (i, &limb) in limbs[..used].iter().enumerate().rev() {
        let mut five = [0u8; 5];
        let mut v = limb;
        for d in five.iter_mut().rev() {
            *d = (v % 58) as u8;
            v /= 58;
        }
        // The most significant limb without its leading zeros.
        let skip = if i == used - 1 {
            five.iter().take_while(|&&d| d == 0).count()
        } else {
            0
        };
        for &d in &five[skip..] {
            digits[n] = BASE58[usize::from(d)];
            n += 1;
        }
    }
    sink.write(ascii(&digits[..n]))
}

/// CRC-32 (IEEE 802.3), as Byron addresses carry it.
pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                crc >> 1 ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A JSON string's content: `"` and `\` escaped, the only characters of
/// printable ASCII that `serde_json` escapes.
pub(crate) fn json_ascii<S: Sink>(sink: &mut S, text: &[u8]) -> Result<(), Full> {
    let mut start = 0;
    for (i, &c) in text.iter().enumerate() {
        let escaped = match c {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            _ => continue,
        };
        sink.write(ascii(&text[start..i]))?;
        sink.write(escaped)?;
        start = i + 1;
    }
    sink.write(ascii(&text[start..]))
}

/// Unix seconds as `YYYY-MM-DD hh:mm:ss UTC` (proleptic Gregorian).
pub(crate) fn utc<S: Sink>(sink: &mut S, secs: u64) -> Result<(), Full> {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    put(
        sink,
        format_args!(
            "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
            rem / 3600,
            rem / 60 % 60,
            rem % 60
        ),
    )
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use std::string::String;

    fn text(f: impl FnOnce(&mut String) -> Result<(), Full>) -> String {
        let mut s = String::new();
        f(&mut s).unwrap();
        s
    }

    #[test]
    fn dates_from_unix_seconds() {
        assert_eq!(text(|s| utc(s, 0)), "1970-01-01 00:00:00 UTC");
        assert_eq!(text(|s| utc(s, 1_596_059_091)), "2020-07-29 21:44:51 UTC");
        assert_eq!(text(|s| utc(s, 951_782_400)), "2000-02-29 00:00:00 UTC");
        assert_eq!(text(|s| utc(s, 4_102_444_799)), "2099-12-31 23:59:59 UTC");
    }

    #[test]
    fn base58_of_known_vectors() {
        // The Bitcoin alphabet's test vectors.
        assert_eq!(text(|s| base58(s, b"Hello World!")), "2NEpo7TZRRrLZSi2U");
        assert_eq!(
            text(|s| base58(s, &[0, 0, 0x28, 0x7f, 0xb4, 0xcd])),
            "11233QC4"
        );
        assert_eq!(text(|s| base58(s, &[0x61])), "2g");
        assert_eq!(text(|s| base58(s, &[0x62, 0x62, 0x62])), "a3gV");
    }

    #[test]
    fn crc32_of_the_check_string() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn bech32_of_a_known_address() {
        // CIP-19's test vector: enterprise address, mainnet, key hash.
        let mut data = [0u8; 29];
        data[0] = 0x61;
        data[1..].copy_from_slice(&[
            0x94, 0x93, 0x31, 0x5c, 0xd9, 0x2e, 0xb5, 0xd8, 0xc4, 0x30, 0x4e, 0x67, 0xb7, 0xe1,
            0x6a, 0xe3, 0x6d, 0x61, 0xd3, 0x45, 0x02, 0x69, 0x46, 0x57, 0x81, 0x1a, 0x2c, 0x8e,
        ]);
        assert_eq!(
            text(|s| bech32(s, "addr", &data)),
            "addr1vx2fxv2umyhttkxyxp8x0dlpdt3k6cwng5pxj3jhsydzers66hrl8"
        );
    }
}
