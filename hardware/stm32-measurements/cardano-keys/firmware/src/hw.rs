//! The CIP-3 PBKDF2 step on the STM32H573 hash unit (HASH, SHA-512 mode).
//!
//! HMAC is built from plain SHA-512 with the inner and outer pad blocks
//! hashed once and their peripheral context reused for every iteration,
//! the same shortcut the software HMAC takes. This works for an empty
//! passphrase, which the hash unit's own HMAC mode would need a zero-length
//! key for.

use cardano_key_core::{self as ck, vectors, XPrv};
use core::hint::black_box;
use embassy_stm32::hash::{Algorithm, Context, DataType, Hash};
use embassy_stm32::mode::Blocking;
use embassy_stm32::peripherals::HASH;
use hmac::{Hmac, Mac};
use rtt_target::rprintln;
use sha2::{Digest, Sha512};

type Unit<'d> = Hash<'d, HASH, Blocking>;

struct Pads<'c> {
    inner: Context<'c>,
    outer: Context<'c>,
}

fn pads<'c>(h: &mut Unit<'_>, password: &[u8]) -> Pads<'c> {
    assert!(
        password.len() <= 128,
        "longer passwords are hashed first; not needed here"
    );
    let mut ipad = [0x36u8; 128];
    let mut opad = [0x5cu8; 128];
    for (i, b) in password.iter().enumerate() {
        ipad[i] ^= b;
        opad[i] ^= b;
    }
    let mut inner = h.start(Algorithm::SHA512, DataType::Width8, None);
    h.update_blocking(&mut inner, &ipad);
    let mut outer = h.start(Algorithm::SHA512, DataType::Width8, None);
    h.update_blocking(&mut outer, &opad);
    Pads { inner, outer }
}

fn hmac(h: &mut Unit<'_>, p: &Pads<'_>, parts: &[&[u8]], out: &mut [u8; 64]) {
    let mut c = p.inner.clone();
    for m in parts {
        h.update_blocking(&mut c, m);
    }
    let mut inner = [0u8; 64];
    h.finish_blocking(c, &mut inner);
    let mut c = p.outer.clone();
    h.update_blocking(&mut c, &inner);
    h.finish_blocking(c, out);
}

/// PBKDF2-HMAC-SHA512, 4096 rounds, 96 bytes, then the CIP-3 bit tweak.
fn master_on_hash_unit(h: &mut Unit<'_>, entropy: &[u8], passphrase: &[u8]) -> XPrv {
    let p = pads(h, passphrase);
    let mut data = [0u8; 128];
    for block in 1..=2u32 {
        let mut u = [0u8; 64];
        hmac(h, &p, &[entropy, &block.to_be_bytes()], &mut u);
        let mut t = u;
        for _ in 1..ck::PBKDF2_ROUNDS {
            let prev = u;
            hmac(h, &p, &[&prev], &mut u);
            for (a, b) in t.iter_mut().zip(u.iter()) {
                *a ^= b;
            }
        }
        data[(block as usize - 1) * 64..block as usize * 64].copy_from_slice(&t);
    }
    data[0] &= 0b1111_1000;
    data[31] &= 0b0001_1111;
    data[31] |= 0b0100_0000;
    let mut k = XPrv {
        kl: [0; 32],
        kr: [0; 32],
        cc: [0; 32],
    };
    k.kl.copy_from_slice(&data[..32]);
    k.kr.copy_from_slice(&data[32..64]);
    k.cc.copy_from_slice(&data[64..96]);
    data.fill(0);
    black_box(&data);
    k
}

#[inline(never)]
pub fn report(h: &mut Unit<'_>) {
    // One SHA-512 of 128 bytes: hash unit against software.
    let block = [0x61u8; 128];
    let (c_hw, d_hw) = crate::cycles(|| {
        let mut ctx = h.start(Algorithm::SHA512, DataType::Width8, None);
        h.update_blocking(&mut ctx, black_box(&block));
        let mut d = [0u8; 64];
        h.finish_blocking(ctx, &mut d);
        d
    });
    let (c_sw, d_sw) = crate::cycles(|| {
        let d: [u8; 64] = Sha512::digest(black_box(&block)).into();
        d
    });
    rprintln!(
        "hash-unit.sha512-128-bytes.cycles={} software.sha512-128-bytes.cycles={} hash-unit.sha512.equals-software={}",
        c_hw,
        c_sw,
        d_hw == d_sw
    );

    // One HMAC-SHA512 with precomputed pads, both sides.
    let msg = [0x62u8; 64];
    let p = pads(h, b"");
    let (c_hw, m_hw) = crate::cycles(|| {
        let mut o = [0u8; 64];
        hmac(h, &p, &[black_box(&msg)], &mut o);
        o
    });
    let keyed = <Hmac<Sha512> as Mac>::new_from_slice(b"").unwrap();
    let (c_sw, m_sw) = crate::cycles(|| {
        let mut m = keyed.clone();
        m.update(black_box(&msg));
        let o: [u8; 64] = m.finalize().into_bytes().into();
        o
    });
    rprintln!(
        "hash-unit.hmac-sha512-iteration.cycles={} software.hmac-sha512-iteration.cycles={} hash-unit.hmac.equals-software={}",
        c_hw,
        c_sw,
        m_hw == m_sw
    );

    // The whole CIP-3 master key on the hash unit, for both CIP-3 vectors
    // and the golden phrase, each checked against the software result.
    let cases: [(&str, &str, &[u8]); 3] = [
        ("cip3", vectors::CIP3_PHRASE, b""),
        (
            "cip3.passphrase-foo",
            vectors::CIP3_PHRASE,
            vectors::CIP3_PASSPHRASE,
        ),
        ("golden", vectors::GOLDEN_PHRASE, b""),
    ];
    for (name, phrase, pass) in cases {
        let mut e = [0u8; 32];
        let n = ck::entropy_from_phrase(phrase, &mut e).unwrap();
        let (c, k) = crate::cycles(|| master_on_hash_unit(h, &e[..n], pass));
        let sw = ck::master_from_entropy(&e[..n], pass);
        rprintln!(
            "hash-unit.master-key.{}.cycles={} hash-unit.master-key.{}.microseconds={} hash-unit.master-key.{}.equals-software={}",
            name,
            c,
            name,
            crate::us(c),
            name,
            k.to_bytes() == sw.to_bytes()
        );
        e.fill(0);
        black_box(&e);
    }
}

/// The golden phrase's master key on the hash unit, for the stack scan.
#[inline(never)]
pub fn master_golden(h: &mut Unit<'_>) {
    let mut e = [0u8; 32];
    let n = ck::entropy_from_phrase(vectors::GOLDEN_PHRASE, &mut e).unwrap();
    let k = master_on_hash_unit(h, &e[..n], b"");
    black_box(&k);
    e.fill(0);
    black_box(&e);
}
