//! STM32H573 measurement firmware: Cardano key derivation and signing.
//!
//! Prints over RTT, one `name=value` line per result:
//! the known-answer section (same lines as `cardano-keys-host`), cycle
//! counts per operation, a constant-time series across distinct secrets with
//! a deliberately variable-time control, stack depth per phase, and the
//! number of copies of each secret left on the stack after each phase.
//! Ends with a semihosting exit so `probe-rs run` returns.
#![no_std]
#![no_main]

use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::hint::black_box;
use core::sync::atomic::{compiler_fence, Ordering};

use cardano_key_core::{self as ck, vectors, XPrv, HARDENED};
use cortex_m::peripheral::DWT;
use curve25519_dalek::edwards::EdwardsPoint;
use curve25519_dalek::scalar::Scalar;
use embassy_stm32::hash::{Hash, InterruptHandler};
use embassy_stm32::{bind_interrupts, pac, peripherals};

mod board;
mod hw;

use board::TXID;

bind_interrupts!(struct Irqs {
    HASH => InterruptHandler<peripherals::HASH>;
});
use rtt_target::{rprint, rprintln, rtt_init_print, ChannelMode};

/// System clock configured below (HSI 64 MHz / 16 * 125 / 2).
const SYSCLK_HZ: u32 = 250_000_000;

/// Third public 15-word phrase, from the cardano-addresses golden test
/// directory `addresses_art_forum_devote_street_sure_rather_head_chuckle_guard_poverty_release_quote_oak_craft_enemy`.
const ART_PHRASE: &str =
    "art forum devote street sure rather head chuckle guard poverty release quote oak craft enemy";

struct Rtt;
impl Write for Rtt {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        rprint!("{}", s);
        Ok(())
    }
}

#[inline(always)]
fn cycles<R>(f: impl FnOnce() -> R) -> (u32, R) {
    compiler_fence(Ordering::SeqCst);
    let t0 = DWT::cycle_count();
    compiler_fence(Ordering::SeqCst);
    let r = f();
    compiler_fence(Ordering::SeqCst);
    let t1 = DWT::cycle_count();
    compiler_fence(Ordering::SeqCst);
    (t1.wrapping_sub(t0), r)
}

fn us(c: u32) -> u32 {
    (c as u64 * 1_000_000 / SYSCLK_HZ as u64) as u32
}

fn timing(name: &str, c: u32) {
    rprintln!(
        "time.{}.cycles={} time.{}.microseconds={}",
        name,
        c,
        name,
        us(c)
    );
}

// ----- stack region: [_stack_end, _stack_start) -------------------------

extern "C" {
    static _stack_end: u32;
    static _stack_start: u32;
}

fn stack_bounds() -> (usize, usize) {
    unsafe {
        (
            &_stack_end as *const u32 as usize,
            &_stack_start as *const u32 as usize,
        )
    }
}

const PAINT: u32 = 0xA5A5_A5A5;

/// Overwrite every unused stack word below the current stack pointer
/// (minus a margin for this function's own frame) with `PAINT`.
#[inline(never)]
fn paint_stack() {
    let (lo, _) = stack_bounds();
    let sp = cortex_m::register::msp::read() as usize - 64;
    let mut p = lo;
    while p < sp {
        unsafe { core::ptr::write_volatile(p as *mut u32, PAINT) };
        p += 4;
    }
}

/// Deepest stack use since the last paint, in bytes from the stack top.
fn stack_depth() -> usize {
    let (lo, hi) = stack_bounds();
    let mut p = lo;
    while p < hi && unsafe { core::ptr::read_volatile(p as *const u32) } == PAINT {
        p += 4;
    }
    hi - p
}

/// Number of places in the stack region holding the `len` bytes at `secret`.
/// Reads the secret one byte at a time so the scanner itself makes no copy.
#[inline(never)]
fn count_on_stack(secret: *const u8, len: usize) -> usize {
    let (lo, hi) = stack_bounds();
    let first = unsafe { core::ptr::read_volatile(secret) };
    let mut n = 0;
    let mut p = lo;
    while p + len <= hi {
        if unsafe { core::ptr::read_volatile(p as *const u8) } == first {
            let mut i = 1;
            while i < len
                && unsafe { core::ptr::read_volatile((p + i) as *const u8) }
                    == unsafe { core::ptr::read_volatile(secret.add(i)) }
            {
                i += 1;
            }
            if i == len {
                n += 1;
            }
        }
        p += 1;
    }
    n
}

// ----- reference copies of the secrets, outside the stack -----------------

struct Vault(UnsafeCell<VaultData>);
unsafe impl Sync for Vault {}
struct VaultData {
    entropy: [u8; 16],
    root: XPrv,
    acct: XPrv,
    child: XPrv,
    child_scalar: [u8; 32],
}
const ZERO_KEY: XPrv = XPrv {
    kl: [0; 32],
    kr: [0; 32],
    cc: [0; 32],
};
static VAULT: Vault = Vault(UnsafeCell::new(VaultData {
    entropy: [0; 16],
    root: ZERO_KEY,
    acct: ZERO_KEY,
    child: ZERO_KEY,
    child_scalar: [0; 32],
}));
fn vault() -> &'static mut VaultData {
    unsafe { &mut *VAULT.0.get() }
}

/// One secret to look for on the stack.
#[derive(Clone, Copy)]
struct Target {
    name: &'static str,
    ptr: *const u8,
    len: usize,
}

fn key_targets(k: &'static XPrv, names: [&'static str; 3]) -> [Target; 3] {
    [
        Target {
            name: names[0],
            ptr: k.kl.as_ptr(),
            len: 32,
        },
        Target {
            name: names[1],
            ptr: k.kr.as_ptr(),
            len: 32,
        },
        Target {
            name: names[2],
            ptr: k.cc.as_ptr(),
            len: 32,
        },
    ]
}

/// Count every target first, then print: printing uses enough stack to
/// overwrite what a phase left in its shallow frames.
#[inline(never)]
fn scan(phase: &str, targets: &[Target]) {
    let mut counts = [0usize; 8];
    for (c, t) in counts.iter_mut().zip(targets.iter()) {
        *c = count_on_stack(t.ptr, t.len);
    }
    for (c, t) in counts.iter().zip(targets.iter()) {
        rprintln!("residue.{}.{}={}", phase, t.name, c);
    }
}

// ----- the phases, each in its own frame ----------------------------------

#[inline(never)]
fn phase_master() {
    let mut e = [0u8; 32];
    let n = ck::entropy_from_phrase(vectors::GOLDEN_PHRASE, &mut e).unwrap();
    let root = ck::master_from_entropy(&e[..n], b"");
    black_box(&root);
    e.fill(0);
    black_box(&e);
}

#[inline(never)]
fn phase_derive(acct: &XPrv) {
    let child = acct.derive(0).derive(0);
    black_box(&child);
}

#[inline(never)]
fn phase_sign(child: &XPrv) {
    let sig = child.sign(&TXID);
    black_box(&sig);
}

/// Positive control for the scanner: leaves one deliberate copy of the
/// child scalar half in its own frame and scans while the frame is live.
#[inline(never)]
fn phase_control() -> usize {
    let mut copy = [0u8; 32];
    for (d, s) in copy.iter_mut().zip(vault().child.kl.iter()) {
        *d = unsafe { core::ptr::read_volatile(s) };
    }
    black_box(&mut copy);
    let n = count_on_stack(vault().child.kl.as_ptr(), 32);
    black_box(&copy);
    n
}

#[cortex_m_rt::entry]
fn main() -> ! {
    rtt_init_print!(ChannelMode::BlockIfFull, 4096);

    let p = board::init();

    let mut cp = cortex_m::Peripherals::take().unwrap();
    cp.DCB.enable_trace();
    cp.DWT.enable_cycle_counter();

    let cfgr1 = pac::RCC.cfgr().read();
    let pll = pac::RCC.pllcfgr(0).read();
    let div = pac::RCC.plldivr(0).read();
    rprintln!(
        "board.sysclk-source={:?} board.pll1.source={:?} board.pll1.prediv={:?} board.pll1.mul={:?} board.pll1.divp={:?} board.icache={} board.flash-latency={:?}",
        cfgr1.sws(),
        pll.pllsrc(),
        pll.divm(),
        div.plln(),
        div.pllp(),
        pac::ICACHE.cr().read().en(),
        pac::FLASH.acr().read().latency()
    );
    let (lo, hi) = stack_bounds();
    rprintln!(
        "board.stack-region={:#x}..{:#x} board.stack-bytes={}",
        lo,
        hi,
        hi - lo
    );

    // Wall-clock cross-check: the host timestamps these marks. The interval
    // between the second and third mark is 2.5e9 cycles (10 s at 250 MHz);
    // the first interval absorbs the start-up latency of the RTT reader.
    let t0 = DWT::cycle_count();
    rprintln!("clock-check.mark0 cycles=0");
    while DWT::cycle_count().wrapping_sub(t0) < 500_000_000 {}
    rprintln!("clock-check.mark1 cycles=500000000");
    let t1 = DWT::cycle_count();
    while DWT::cycle_count().wrapping_sub(t1) < 2_500_000_000 {}
    rprintln!("clock-check.mark2 cycles=3000000000");

    // Every phase below runs in its own frame, so main's frame holds no
    // secret and the stack scans attribute what they find to the phase.
    known_answer();
    costs();

    // ----- stack depth per phase ------------------------------------------
    paint_stack();
    rprintln!("stack.idle.bytes={}", stack_depth());
    paint_stack();
    phase_master();
    rprintln!("stack.master-key.bytes={}", stack_depth());
    paint_stack();
    phase_derive(&vault().acct);
    rprintln!("stack.derive-two-soft.bytes={}", stack_depth());
    paint_stack();
    phase_sign(&vault().child);
    rprintln!("stack.sign.bytes={}", stack_depth());

    // ----- secret copies left on the stack after each phase ---------------
    // Each phase: paint, scan (before), run, scan (after). No wipe between
    // the phase and the second scan: what a phase leaves is what anyone
    // reading RAM afterwards would find.
    let v = vault();
    let child = key_targets(&v.child, ["child.kl", "child.kr", "child.chain-code"]);
    let acct = key_targets(&v.acct, ["account.kl", "account.kr", "account.chain-code"]);
    let root = key_targets(&v.root, ["root.kl", "root.kr", "root.chain-code"]);
    let entropy = Target {
        name: "entropy",
        ptr: v.entropy.as_ptr(),
        len: 16,
    };
    let scalar = Target {
        name: "child.scalar-reduced",
        ptr: v.child_scalar.as_ptr(),
        len: 32,
    };
    let [c0, c1, c2] = child;
    let child_and_scalar = [c0, c1, c2, scalar];

    paint_stack();
    scan("control.before", &child_and_scalar[..1]);
    let live = phase_control();
    scan("control.after-return", &child_and_scalar[..1]);
    rprintln!("residue.control.live-copy.child.kl={}", live);

    let [r0, r1, r2] = root;
    let master_targets = [entropy, r0, r1, r2];
    paint_stack();
    scan("master-key.before", &master_targets);
    phase_master();
    scan("master-key", &master_targets);

    let [a0, a1, a2] = acct;
    let derive_targets = [
        a0,
        a1,
        a2,
        child_and_scalar[0],
        child_and_scalar[1],
        child_and_scalar[2],
    ];
    paint_stack();
    scan("derive-two-soft.before", &derive_targets);
    phase_derive(&v.acct);
    scan("derive-two-soft", &derive_targets);

    paint_stack();
    scan("sign.before", &child_and_scalar);
    phase_sign(&v.child);
    scan("sign", &child_and_scalar);

    paint_stack();
    scan("after-wipe", &child_and_scalar);

    // ----- the hash unit (HASH, SHA-512) for the PBKDF2 step --------------
    // Last, because its interrupt is enabled from here on.
    let mut hash = Hash::new_blocking(p.HASH, Irqs);
    hw::report(&mut hash);
    paint_stack();
    scan("hash-unit-master-key.before", &master_targets);
    hw::master_golden(&mut hash);
    scan("hash-unit-master-key", &master_targets);

    rprintln!("measurement.end");
    board::exit(true)
}

#[inline(never)]
fn known_answer() {
    rprintln!("known-answer.begin");
    vectors::report(&mut Rtt, &TXID).unwrap();
    rprintln!("known-answer.end");
}

/// An operation timed across the constant-time keys: name, cycles for one key.
type TimedOp = (&'static str, fn(&XPrv) -> u32);

/// Cycle counts per operation and the constant-time series. Leaves the
/// reference copies of the secrets in the static vault.
#[inline(never)]
fn costs() {
    let mut e = [0u8; 32];
    let (c, n) = cycles(|| ck::entropy_from_phrase(vectors::GOLDEN_PHRASE, &mut e).unwrap());
    timing("phrase-to-entropy.12-words", c);
    let (c, root) = cycles(|| ck::master_from_entropy(black_box(&e[..n]), b""));
    timing("master-key.pbkdf2-4096", c);
    let (c, acct) = cycles(|| root.derive_path(black_box(&vectors::ACCOUNT_0)));
    timing("derive.account.3-hardened", c);
    let (c, ext) = cycles(|| acct.derive(black_box(0)));
    timing("derive.one-soft", c);
    let (c, child) = cycles(|| ext.derive(black_box(0)));
    timing("derive.one-soft.second", c);
    let (c, h) = cycles(|| acct.derive(black_box(HARDENED)));
    timing("derive.one-hardened", c);
    black_box(&h);
    let (c, pk) = cycles(|| child.public_key());
    timing("public-key", c);
    let (c, sig) = cycles(|| child.sign(black_box(&TXID)));
    timing("sign.32-byte-message", c);
    let (c, ok) = cycles(|| ck::verify(&pk, &TXID, &sig));
    timing("verify", c);
    rprintln!("time.verify.result={}", ok);
    let (c, full) = cycles(|| {
        let mut e2 = [0u8; 32];
        let n2 = ck::entropy_from_phrase(vectors::GOLDEN_PHRASE, &mut e2).unwrap();
        let r = ck::master_from_entropy(&e2[..n2], b"");
        let k = r.derive_path(&[1852 | HARDENED, 1815 | HARDENED, HARDENED, 0, 0]);
        k.sign(&TXID)
    });
    timing("phrase-to-signature", c);
    rprintln!("time.phrase-to-signature.same-signature={}", full == sig);

    // Eight distinct secret keys: hardened children 0..7 of account 0.
    rprintln!("constant-time.begin keys=8");
    let keys: [XPrv; 8] = core::array::from_fn(|j| acct.derive(HARDENED + j as u32));
    let ops: [TimedOp; 5] = [
        ("derive-hardened", |k| {
            cycles(|| k.derive(black_box(HARDENED + 7))).0
        }),
        ("derive-soft", |k| cycles(|| k.derive(black_box(5))).0),
        ("public-key", |k| cycles(|| k.public_key()).0),
        ("sign", |k| cycles(|| k.sign(black_box(&TXID))).0),
        ("control.vartime-double-scalar-mul", |k| {
            let s = Scalar::from_bytes_mod_order(k.kl);
            let a = EdwardsPoint::mul_base(&s);
            cycles(|| EdwardsPoint::vartime_double_scalar_mul_basepoint(&s, &a, &s)).0
        }),
    ];
    for (name, op) in ops.iter() {
        series(name, keys.len(), |j| op(&keys[j]));
    }
    // PBKDF2 over four distinct 16-byte entropies (the golden one, one byte flipped).
    let entropies: [[u8; 16]; 4] = core::array::from_fn(|j| {
        let mut v = [0u8; 16];
        v.copy_from_slice(&e[..16]);
        v[j] ^= 0x5a;
        v
    });
    series("master-key", entropies.len(), |j| {
        cycles(|| ck::master_from_entropy(black_box(&entropies[j]), b"")).0
    });
    // Phrase decoding (bip39 binary search over the word list): the two
    // public 15-word phrases.
    let phrases = [vectors::CIP3_PHRASE, ART_PHRASE];
    series("phrase-to-entropy.15-words", phrases.len(), |j| {
        let mut v = [0u8; 32];
        cycles(|| ck::entropy_from_phrase(black_box(phrases[j]), &mut v)).0
    });
    rprintln!("constant-time.end");

    let v = vault();
    v.entropy.copy_from_slice(&e[..16]);
    v.root = root.clone();
    v.acct = acct.clone();
    v.child = child.clone();
    v.child_scalar = Scalar::from_bytes_mod_order(child.kl).to_bytes();
    e.fill(0);
    black_box(&e);
}

/// Time `op(j)` for each of `n` secrets (at most 8): one discarded warm-up
/// pass, then a pass in index order and a pass in reverse order. Both rows
/// are printed in index order, so a cost that follows the secret shows in
/// the same column of both rows, and one that follows the position does not.
fn series(name: &str, n: usize, op: impl Fn(usize) -> u32) {
    for j in 0..n {
        black_box(op(j));
    }
    let mut fwd = [0u32; 8];
    let mut rev = [0u32; 8];
    for (j, slot) in fwd[..n].iter_mut().enumerate() {
        *slot = op(j);
    }
    for (j, slot) in rev[..n].iter_mut().enumerate().rev() {
        *slot = op(j);
    }
    let all = fwd[..n].iter().chain(rev[..n].iter());
    let spread = all.clone().max().unwrap() - all.min().unwrap();
    rprintln!("constant-time.{}.key-order.cycles={:?}", name, &fwd[..n]);
    rprintln!(
        "constant-time.{}.reverse-order.cycles={:?}",
        name,
        &rev[..n]
    );
    rprintln!("constant-time.{}.spread={}", name, spread);
}
