//! The kit's controls: six GPIO inputs on the Arduino header CN15 (D2 to
//! D7), active low with the internal pull-ups, read every millisecond by
//! the SysTick interrupt into a queue of level changes that the shared
//! qualifiers read through `panel_input::lines`.
//!
//! Pins: UM3143 Rev 2 tables 31 and 32; none is supplied by VDDIO2
//! (RM0481 Rev 6 section 10.2). Registers: RM0481 (non-secure aliases).

use crate::{modify32, read32};
use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};
use cortex_m::interrupt::{free, Mutex};
use cortex_m::peripheral::syst::SystClkSource;
use cortex_m::peripheral::SYST;
use cortex_m_rt::exception;
use panel_input::lines::{Change, Changes};
use panel_input::replay::{Trace, MAX_CHANGES};
use panel_input::{CONFIRM, DOWN, LEFT, MODE, RIGHT, UP};

const RCC_AHB2ENR: usize = 0x4402_0c8c;
const GPIOB: usize = 0x4202_0400;
const GPIOG: usize = 0x4202_1800;
const GPIOH: usize = 0x4202_1c00;
const IDR: usize = 0x10;

/// Port, pin and `panel-input` bit of each control.
pub const PINS: [(usize, u32, u8); 6] = [
    (GPIOG, 15, UP),     // D2, CN15 pin 3
    (GPIOB, 5, RIGHT),   // D3, CN15 pin 4
    (GPIOG, 4, DOWN),    // D4, CN15 pin 5
    (GPIOH, 11, LEFT),   // D5, CN15 pin 6
    (GPIOH, 10, MODE),   // D6, CN15 pin 7
    (GPIOG, 5, CONFIRM), // D7, CN15 pin 8
];

/// Ports B, G and H clocked; each pin an input (`MODER` 00, the reset state
/// is analog) with its pull-up (`PUPDR` 01). The pins are never driven.
pub fn init_pins() {
    let ports = (1 << 1) | (1 << 6) | (1 << 7);
    modify32(RCC_AHB2ENR, ports, ports);
    let _ = read32(RCC_AHB2ENR);
    for (port, pin, _) in PINS {
        modify32(port, 0b11 << (2 * pin), 0);
        modify32(port + 0x0c, 0b11 << (2 * pin), 0b01 << (2 * pin));
    }
}

/// The controls down now, as `panel-input` levels.
pub fn read_levels() -> u8 {
    let (b, g, h) = (
        read32(GPIOB + IDR),
        read32(GPIOG + IDR),
        read32(GPIOH + IDR),
    );
    PINS.iter().fold(0, |levels, &(port, pin, bit)| {
        let idr = match port {
            GPIOB => b,
            GPIOG => g,
            _ => h,
        };
        levels | (u8::from(idr >> pin & 1 == 0) << bit)
    })
}

/// The letters a trace uses for `levels` (`.` for none).
pub fn letters(levels: u8, out: &mut [u8; 7]) -> &str {
    let mut n = 0;
    for (bit, c) in [
        (UP, b'U'),
        (RIGHT, b'R'),
        (DOWN, b'D'),
        (LEFT, b'L'),
        (MODE, b'M'),
        (CONFIRM, b'C'),
    ] {
        if levels >> bit & 1 == 1 {
            out[n] = c;
            n += 1;
        }
    }
    if n == 0 {
        out[0] = b'.';
        n = 1;
    }
    core::str::from_utf8(&out[..n]).unwrap_or(".")
}

/// Changes the sampler holds until the main loop takes them.
pub const QUEUE: usize = 512;

/// A page is being drawn (set around each page write).
pub static DRAWING: AtomicBool = AtomicBool::new(false);
/// The control: while a page is drawn, the sampler reads nothing.
pub static MASK_WHILE_DRAWING: AtomicBool = AtomicBool::new(false);

const ZERO: Change = Change { at: 0, levels: 0 };

/// What the sampler reads: the pins, or a trace's level at each
/// millisecond (the real-time replay).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Feed {
    Pins,
    Trace,
}

struct Sampler {
    ring: [Change; QUEUE],
    head: usize,
    len: usize,
    deepest: usize,
    lost: u32,
    lost_total: u32,
    wall: u32,
    last: u8,
    last_move: u8,
    feed: Feed,
    trace: [Change; MAX_CHANGES],
    trace_len: usize,
    trace_next: usize,
    trace_level: u8,
}

impl Sampler {
    const fn new() -> Self {
        Sampler {
            ring: [ZERO; QUEUE],
            head: 0,
            len: 0,
            deepest: 0,
            lost: 0,
            lost_total: 0,
            wall: 0,
            last: 0,
            last_move: 0,
            feed: Feed::Pins,
            trace: [ZERO; MAX_CHANGES],
            trace_len: 0,
            trace_next: 0,
            trace_level: 0,
        }
    }

    fn read(&mut self) -> u8 {
        match self.feed {
            Feed::Pins => read_levels(),
            Feed::Trace => {
                while self.trace_next < self.trace_len
                    && self.trace[self.trace_next].at <= self.wall
                {
                    self.trace_level = self.trace[self.trace_next].levels;
                    self.trace_next += 1;
                }
                self.trace_level
            }
        }
    }

    /// Read the levels at the current millisecond and queue them if they
    /// changed.
    fn sample(&mut self) {
        let levels = self.read();
        if levels == self.last {
            return;
        }
        self.last = levels;
        if levels != 0 {
            self.last_move = levels;
        }
        if self.len == QUEUE {
            self.lost += 1;
            self.lost_total += 1;
            return;
        }
        self.ring[(self.head + self.len) % QUEUE] = Change {
            at: self.wall,
            levels,
        };
        self.len += 1;
        self.deepest = self.deepest.max(self.len);
    }

    fn tick(&mut self) {
        self.wall = self.wall.wrapping_add(1);
        if MASK_WHILE_DRAWING.load(Relaxed) && DRAWING.load(Relaxed) {
            return;
        }
        self.sample();
    }

    fn pop(&mut self) -> Option<Change> {
        if self.len == 0 {
            return None;
        }
        let c = self.ring[self.head];
        self.ring[self.head] = ZERO;
        self.head = (self.head + 1) % QUEUE;
        self.len -= 1;
        Some(c)
    }

    /// Start again at millisecond 0. The pins start from the levels they
    /// read now; a replayed trace starts from none down, its change at
    /// millisecond 0 queued like any other, as the host offers it.
    fn restart(&mut self, feed: Feed) {
        self.ring = [ZERO; QUEUE];
        self.head = 0;
        self.len = 0;
        self.deepest = 0;
        self.lost = 0;
        self.lost_total = 0;
        self.wall = 0;
        self.trace_next = 0;
        self.trace_level = 0;
        self.feed = feed;
        self.last_move = 0;
        match feed {
            Feed::Pins => self.last = self.read(),
            Feed::Trace => {
                self.last = 0;
                self.sample();
            }
        }
    }
}

static SAMPLER: Mutex<RefCell<Sampler>> = Mutex::new(RefCell::new(Sampler::new()));

#[exception]
fn SysTick() {
    free(|cs| SAMPLER.borrow(cs).borrow_mut().tick());
}

/// Start the 1 ms interrupt on the core clock.
pub fn start_sampler(syst: &mut SYST) {
    syst.set_clock_source(SystClkSource::Core);
    syst.set_reload(crate::clock::HZ / 1000 - 1);
    syst.clear_current();
    syst.enable_interrupt();
    syst.enable_counter();
}

/// Read the pins from millisecond 0 on; the levels now are where it starts.
pub fn sample_pins() -> u8 {
    free(|cs| {
        let mut s = SAMPLER.borrow(cs).borrow_mut();
        s.restart(Feed::Pins);
        s.last
    })
}

/// Read `trace` as if from the pins, from millisecond 0 on, in real time;
/// its source starts from none down, as the host's does (a change at 0 is
/// queued).
pub fn sample_trace(trace: &Trace) {
    free(|cs| {
        let mut s = SAMPLER.borrow(cs).borrow_mut();
        let n = trace.len.min(MAX_CHANGES);
        s.trace[..n].copy_from_slice(&trace.changes[..n]);
        s.trace[n..].fill(ZERO);
        s.trace_len = n;
        s.restart(Feed::Trace);
    });
}

/// The deepest the queue got since the last start, and the changes lost.
pub fn queue_stats() -> (usize, u32) {
    free(|cs| {
        let s = SAMPLER.borrow(cs).borrow();
        (s.deepest, s.lost_total)
    })
}

/// The millisecond the sampler is at.
pub fn wall() -> u32 {
    free(|cs| SAMPLER.borrow(cs).borrow().wall)
}

/// Slots of the queue holding anything (a change not yet taken, or
/// residue), and of its copy of a replayed trace.
pub fn residue() -> (usize, usize) {
    free(|cs| {
        let s = SAMPLER.borrow(cs).borrow();
        let ring = s.ring.iter().filter(|c| **c != ZERO).count();
        let trace = s.trace.iter().filter(|c| **c != ZERO).count();
        (ring, trace)
    })
}

/// After a PIN entry: zero every queue slot that holds no change still to
/// come (taking a change already zeroes its slot), and forget the last
/// move. Changes not yet taken stay: they belong to what comes next, and
/// the clock runs on.
pub fn clear() {
    free(|cs| {
        let mut s = SAMPLER.borrow(cs).borrow_mut();
        for i in s.len..QUEUE {
            let at = (s.head + i) % QUEUE;
            s.ring[at] = ZERO;
        }
        s.last_move = 0;
    });
}

/// The last levels with something down: what a careless screen could leak
/// (the secrecy control uses it; nothing else does).
pub fn last_move() -> u8 {
    free(|cs| SAMPLER.borrow(cs).borrow().last_move)
}

/// The sampler as the shared source sees it.
pub struct BoardChanges {
    /// A replayed trace's end, after which time stops.
    pub end: Option<u32>,
    /// Print each change as a `TRACE` line (paging only, never a PIN).
    pub log: bool,
}

impl Changes for BoardChanges {
    fn take(&mut self) -> Option<Change> {
        let c = free(|cs| SAMPLER.borrow(cs).borrow_mut().pop())?;
        if self.log {
            let mut buf = [0; 7];
            rtt_target::rprintln!("TRACE {} {}", c.at, letters(c.levels, &mut buf));
        }
        Some(c)
    }
    fn wall(&mut self) -> u32 {
        wall()
    }
    fn end(&self) -> Option<u32> {
        self.end
    }
    fn levels(&mut self) -> u8 {
        free(|cs| SAMPLER.borrow(cs).borrow().last)
    }
    fn lost(&mut self) -> u32 {
        free(|cs| core::mem::take(&mut SAMPLER.borrow(cs).borrow_mut().lost))
    }
}

/// Read nothing: the sampler idles until a trace or the pins are given.
pub fn sample_nothing() {
    free(|cs| {
        let mut s = SAMPLER.borrow(cs).borrow_mut();
        s.trace = [ZERO; MAX_CHANGES];
        s.trace_len = 0;
        s.restart(Feed::Trace);
    });
}
