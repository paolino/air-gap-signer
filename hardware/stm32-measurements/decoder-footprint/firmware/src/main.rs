//! Runs the Cardano transaction decoder on the STM32H573 with nothing but
//! an allocator, and reports over RTT what each input costs: processor
//! cycles, deepest stack use, heap held at once and the heap address range
//! it needed, together with the review JSON itself.
//!
//! The run, in order:
//!
//! ```text
//! CHIP / LAYOUT                 identity, flash size and clock registers read from the chip; memory layout
//! SPIN-START / SPIN-END         a fixed number of cycles between two lines: the host's timestamps give the clock
//! CONTROL stack / CONTROL heap  known stack and heap use, measured the same way as the decoder
//! per input, at the reset clock (32 MHz, instruction cache off):
//!   MEASURE name=<n> input_bytes output_bytes cycles stack_bytes heap_peak_bytes heap_peak_allocator_bytes heap_high_water_bytes allocations
//!   JSON name=<n> <review JSON exactly as the decoder returns it>   or   REFUSED name=<n> <reason>
//!   HEAP-AFTER name=<n> live_bytes=<still allocated after the output is dropped>
//! CLOCK, SPIN-*                 instruction cache on, oscillator undivided (64 MHz), checked again
//! TIME name=<n> ok cycles       per input, at that clock
//! HOSTILE-START, CHECK, MEASURE, HOSTILE-JSON or HOSTILE-REFUSED   per nested input (see HOSTILE),
//!   at 64 MHz; CHECK name=<n> within_limit cycles stack_bytes heap_peak_bytes is the nesting
//!   check alone
//! DONE
//! ```
//!
//! `heap_peak_bytes` is the most the decoder held at once, as requested;
//! `heap_peak_allocator_bytes` the same peak with the allocator's block
//! headers and alignment; `heap_high_water_bytes` the highest heap address
//! reached, holes between blocks included: the heap the decoder needs.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::string::{String, ToString};
use core::alloc::{GlobalAlloc, Layout};
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use cortex_m::peripheral::DWT;
use cortex_m_rt::entry;
use embedded_alloc::LlffHeap;
use rtt_target::{rprintln, rtt_init, ChannelMode};

/// The inputs decoded on the board and compared with the Pi: the four
/// mainnet fixtures of `interpreters/cardano-tx`, the transaction at the
/// size limit, and bytes that are not a transaction (refused, as on the
/// Pi).
static INPUTS: &[(&str, &[u8])] = &[
    (
        "0a0f9d4c3b15",
        include_bytes!("../../../../../interpreters/cardano-tx/tests/fixtures/0a0f9d4c3b15.cbor"),
    ),
    (
        "46581875a39e",
        include_bytes!("../../../../../interpreters/cardano-tx/tests/fixtures/46581875a39e.cbor"),
    ),
    (
        "9d9da28fdba6",
        include_bytes!("../../../../../interpreters/cardano-tx/tests/fixtures/9d9da28fdba6.cbor"),
    ),
    (
        "f7f38dff538e",
        include_bytes!("../../../../../interpreters/cardano-tx/tests/fixtures/f7f38dff538e.cbor"),
    ),
    (
        "size-limit-16384",
        include_bytes!("../../inputs/size-limit-16384.cbor"),
    ),
    (
        "not-a-transaction",
        include_bytes!("../../inputs/not-a-transaction.cbor"),
    ),
];

/// Deeply nested inputs (`deep-nesting-tx`): first at the decoder's limit
/// of 256 levels and one over (the item's own levels are 6 fewer for the
/// datum, 2 for the metadatum, 3 for the native script), then as deep as
/// their size allows: about 1,000 levels at 2500 bytes, 4,500 at 6000,
/// 14,900 at 16384, all refused since the limit; last, the same nesting
/// inside embedded CBOR tagged 25 or 0 instead of 24, which the decoder
/// reads all the same (a reference script 249 levels deep is 255 in all).
static HOSTILE: &[(&str, &[u8])] = &[
    (
        "deep-datum-levels-250",
        include_bytes!("../../inputs/deep-datum-levels-250.cbor"),
    ),
    (
        "deep-datum-levels-251",
        include_bytes!("../../inputs/deep-datum-levels-251.cbor"),
    ),
    (
        "deep-metadata-levels-254",
        include_bytes!("../../inputs/deep-metadata-levels-254.cbor"),
    ),
    (
        "deep-metadata-levels-255",
        include_bytes!("../../inputs/deep-metadata-levels-255.cbor"),
    ),
    (
        "deep-native-levels-253",
        include_bytes!("../../inputs/deep-native-levels-253.cbor"),
    ),
    (
        "deep-native-levels-10001",
        include_bytes!("../../inputs/deep-native-levels-10001.cbor"),
    ),
    (
        "deep-datum-2500",
        include_bytes!("../../inputs/deep-datum-2500.cbor"),
    ),
    (
        "deep-metadata-2500",
        include_bytes!("../../inputs/deep-metadata-2500.cbor"),
    ),
    (
        "deep-metadata-6000",
        include_bytes!("../../inputs/deep-metadata-6000.cbor"),
    ),
    (
        "deep-datum-6000",
        include_bytes!("../../inputs/deep-datum-6000.cbor"),
    ),
    (
        "deep-datum-16384",
        include_bytes!("../../inputs/deep-datum-16384.cbor"),
    ),
    (
        "deep-metadata-16384",
        include_bytes!("../../inputs/deep-metadata-16384.cbor"),
    ),
    (
        "deep-datum-levels-251-tag-25",
        include_bytes!("../../inputs/deep-datum-levels-251-tag-25.cbor"),
    ),
    (
        "deep-datum-levels-251-tag-0",
        include_bytes!("../../inputs/deep-datum-levels-251-tag-0.cbor"),
    ),
    (
        "deep-reference-levels-249-tag-25",
        include_bytes!("../../inputs/deep-reference-levels-249-tag-25.cbor"),
    ),
    (
        "deep-reference-levels-251-tag-25",
        include_bytes!("../../inputs/deep-reference-levels-251-tag-25.cbor"),
    ),
    (
        "deep-reference-levels-9929-tag-25",
        include_bytes!("../../inputs/deep-reference-levels-9929-tag-25.cbor"),
    ),
    (
        "deep-datum-6000-tag-25",
        include_bytes!("../../inputs/deep-datum-6000-tag-25.cbor"),
    ),
    (
        "deep-datum-16384-tag-25",
        include_bytes!("../../inputs/deep-datum-16384-tag-25.cbor"),
    ),
];

/// Heap given to the decoder: as much as the 640 KiB allow while leaving
/// the stack about 60 KiB (the decoder was measured using under 12 KiB).
const HEAP_BYTES: usize = 576 * 1024;
/// Word written over the unused stack so that the deepest write shows.
const PAINT: u32 = 0xC0DE_CAFE;

/// The board's allocator, counting what the decoder holds.
struct Counting {
    heap: LlffHeap,
    live: AtomicUsize,
    peak: AtomicUsize,
    peak_allocator: AtomicUsize,
    count: AtomicUsize,
    /// Start of the heap region, and the highest end address (as an offset
    /// from it) of any block handed out: the heap the decoder really needs,
    /// holes between blocks included.
    start: AtomicUsize,
    high_water: AtomicUsize,
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { self.heap.alloc(layout) };
        if !p.is_null() {
            let live = self.live.fetch_add(layout.size(), Relaxed) + layout.size();
            self.peak.fetch_max(live, Relaxed);
            self.peak_allocator.fetch_max(self.heap.used(), Relaxed);
            self.count.fetch_add(1, Relaxed);
            let end = p as usize + layout.size() - self.start.load(Relaxed);
            self.high_water.fetch_max(end, Relaxed);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { self.heap.dealloc(ptr, layout) };
        self.live.fetch_sub(layout.size(), Relaxed);
    }
}

#[global_allocator]
static HEAP: Counting = Counting {
    heap: LlffHeap::empty(),
    live: AtomicUsize::new(0),
    peak: AtomicUsize::new(0),
    peak_allocator: AtomicUsize::new(0),
    count: AtomicUsize::new(0),
    start: AtomicUsize::new(0),
    high_water: AtomicUsize::new(0),
};

extern "C" {
    /// Lowest address of the stack, set by the cortex-m-rt linker script.
    static mut _stack_end: u32;
}

/// Fill the stack below the caller's frame with `PAINT`.
#[inline(never)]
fn paint_stack() {
    let bottom = core::ptr::addr_of_mut!(_stack_end) as usize;
    // Leave a margin under this function's own frame.
    let top = cortex_m::register::msp::read() as usize - 256;
    let mut p = bottom;
    while p < top {
        unsafe { core::ptr::write_volatile(p as *mut u32, PAINT) };
        p += 4;
    }
}

/// The lowest stack address written since `paint_stack`.
fn deepest_stack_write() -> usize {
    let bottom = core::ptr::addr_of_mut!(_stack_end) as usize;
    let mut p = bottom;
    while unsafe { core::ptr::read_volatile(p as *const u32) } == PAINT {
        p += 4;
    }
    p
}

/// What the Raspberry Pi path returns for one transaction: the review
/// JSON as a string, or nothing if it is not a transaction.
#[cfg(not(feature = "without-decoder"))]
#[inline(never)]
fn decode(cbor: &[u8]) -> Result<String, String> {
    cardano_tx::describe(cbor).map(|json| json.to_string())
}

#[cfg(feature = "without-decoder")]
#[inline(never)]
fn decode(cbor: &[u8]) -> Result<String, String> {
    Err(core::hint::black_box(cbor).len().to_string())
}

/// The nesting check alone, as `describe` runs it before decoding.
#[cfg(not(feature = "without-decoder"))]
#[inline(never)]
fn check(cbor: &[u8]) -> bool {
    cardano_tx::check_nesting(cbor).is_ok()
}

#[cfg(feature = "without-decoder")]
#[inline(never)]
fn check(cbor: &[u8]) -> bool {
    core::hint::black_box(cbor).is_empty()
}

/// What one call cost: cycles, deepest stack, heap held at once.
struct Cost {
    cycles: u32,
    stack: usize,
    heap_peak: usize,
    heap_peak_allocator: usize,
    heap_high_water: usize,
    allocations: usize,
}

/// Run `f` once and measure it. Nothing else runs meanwhile: no
/// interrupts are enabled.
fn measure<R>(f: impl FnOnce() -> R) -> (R, Cost) {
    let heap_before = HEAP.live.load(Relaxed);
    let allocator_before = HEAP.heap.used();
    HEAP.peak.store(heap_before, Relaxed);
    HEAP.peak_allocator.store(allocator_before, Relaxed);
    HEAP.count.store(0, Relaxed);
    HEAP.high_water.store(0, Relaxed);
    paint_stack();
    let sp = cortex_m::register::msp::read() as usize;
    let start = DWT::cycle_count();
    let r = f();
    let cycles = DWT::cycle_count().wrapping_sub(start);
    let cost = Cost {
        cycles,
        stack: sp - deepest_stack_write(),
        heap_peak: HEAP.peak.load(Relaxed) - heap_before,
        heap_peak_allocator: HEAP.peak_allocator.load(Relaxed) - allocator_before,
        heap_high_water: HEAP.high_water.load(Relaxed),
        allocations: HEAP.count.load(Relaxed),
    };
    (r, cost)
}

/// Positive control for the stack measurement: a known 4096-byte frame.
#[inline(never)]
fn use_4096_bytes_of_stack() -> u8 {
    let mut buf = [0u8; 4096];
    core::hint::black_box(&mut buf);
    buf[17]
}

/// Positive control for the heap measurement: a known 10000-byte block.
#[inline(never)]
fn hold_10000_bytes_of_heap() -> usize {
    let v: alloc::vec::Vec<u8> = alloc::vec::Vec::with_capacity(10_000);
    core::hint::black_box(&v).capacity()
}

// Register addresses from the STM32H5 reference manual (RM0481), non-secure
// aliases.
const DBGMCU_IDCODE: usize = 0x4402_4000;
const FLASH_SIZE: usize = 0x08ff_f80c;
const RCC_CR: usize = 0x4402_0c00;
const RCC_CFGR1: usize = 0x4402_0c1c;
const FLASH_ACR: usize = 0x4002_2000;
const ICACHE_CR: usize = 0x4003_0400;
const ICACHE_SR: usize = 0x4003_0404;

/// Busy-wait `cycles` processor cycles between two report lines, so the
/// host's timestamps of those lines give the clock frequency independently
/// of the clock registers.
fn spin_marked(label: &str, cycles: u32) {
    rprintln!("SPIN-START {} cycles={}", label, cycles);
    let start = DWT::cycle_count();
    while DWT::cycle_count().wrapping_sub(start) < cycles {}
    rprintln!("SPIN-END {}", label);
}

/// Turn the instruction cache on and the internal oscillator divider off
/// (32 MHz to 64 MHz): both within the reset voltage scale and flash wait
/// states.
/// Give the host time to read what is left in the report buffer before the
/// run ends: probe-rs stops reading once the firmware exits.
fn drain() {
    let start = DWT::cycle_count();
    while DWT::cycle_count().wrapping_sub(start) < 32_000_000 {}
}

fn speed_up() {
    while read32(ICACHE_SR) & 1 != 0 {}
    write32(ICACHE_CR, read32(ICACHE_CR) | 1);
    write32(RCC_CR, read32(RCC_CR) & !(0b11 << 3));
    while read32(RCC_CR) & (1 << 5) == 0 {}
}

fn write32(addr: usize, value: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, value) }
}

fn read32(addr: usize) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

#[entry]
fn main() -> ! {
    let channels = rtt_init! {
        up: { 0: { size: 4096, mode: ChannelMode::BlockIfFull, name: "Terminal" } }
    };
    rtt_target::set_print_channel(channels.up.0);

    static mut HEAP_MEM: [MaybeUninit<u8>; HEAP_BYTES] = [MaybeUninit::uninit(); HEAP_BYTES];
    let heap_start = core::ptr::addr_of_mut!(HEAP_MEM) as usize;
    HEAP.start.store(heap_start, Relaxed);
    unsafe { HEAP.heap.init(heap_start, HEAP_BYTES) };
    // A stack overflow faults instead of running into the heap.
    let stack_bottom = core::ptr::addr_of_mut!(_stack_end) as usize;
    unsafe { cortex_m::register::msplim::write(stack_bottom as u32) };

    let mut core = cortex_m::Peripherals::take().unwrap();
    core.DCB.enable_trace();
    DWT::unlock();
    core.DWT.enable_cycle_counter();

    // Facts about the chip and its clock, read back rather than assumed.
    rprintln!(
        "CHIP idcode=0x{:08x} flash_size_kib={} rcc_cr=0x{:08x} rcc_cfgr1=0x{:08x} flash_acr=0x{:08x} icache_cr=0x{:08x}",
        read32(DBGMCU_IDCODE),
        read32(FLASH_SIZE) & 0xffff,
        read32(RCC_CR),
        read32(RCC_CFGR1),
        read32(FLASH_ACR),
        read32(ICACHE_CR),
    );
    rprintln!(
        "LAYOUT heap_bytes={} heap_start=0x{:08x} stack_top=0x{:08x} stack_bottom=0x{:08x} stack_limit=0x{:08x}",
        HEAP_BYTES,
        heap_start,
        cortex_m::register::msp::read(),
        stack_bottom,
        cortex_m::register::msplim::read(),
    );

    spin_marked("reset-clock", 128_000_000);

    let (_, c) = measure(use_4096_bytes_of_stack);
    rprintln!(
        "CONTROL stack expected_at_least=4096 stack_bytes={} cycles={}",
        c.stack,
        c.cycles
    );
    let (_, c) = measure(hold_10000_bytes_of_heap);
    rprintln!(
        "CONTROL heap expected=10000 heap_peak_bytes={} heap_peak_allocator_bytes={} heap_high_water_bytes={} allocations={}",
        c.heap_peak, c.heap_peak_allocator, c.heap_high_water, c.allocations
    );

    for (name, cbor) in INPUTS {
        let (out, c) = measure(|| decode(cbor));
        report(name, cbor, &out, &c);
        // The same two forms `pi-review-json` prints for the Pi path.
        match &out {
            Ok(json) => {
                rprintln!("JSON name={} {}", name, json);
            }
            Err(reason) => {
                rprintln!("REFUSED name={} {}", name, reason);
            }
        }
        drop(out);
        rprintln!(
            "HEAP-AFTER name={} live_bytes={}",
            name,
            HEAP.live.load(Relaxed)
        );
    }

    // Second pass, timing only, with the instruction cache on and the
    // internal oscillator undivided (64 MHz). Nothing else changes: same
    // voltage scale, same three flash wait states.
    speed_up();
    rprintln!(
        "CLOCK rcc_cr=0x{:08x} icache_cr=0x{:08x} flash_acr=0x{:08x}",
        read32(RCC_CR),
        read32(ICACHE_CR),
        read32(FLASH_ACR),
    );
    spin_marked("fast-clock", 256_000_000);
    for (name, cbor) in INPUTS {
        let (out, c) = measure(|| decode(cbor));
        rprintln!("TIME name={} ok={} cycles={}", name, out.is_ok(), c.cycles);
    }

    // Last, because before the nesting limit one of them exhausted the heap
    // and ended the run. Still at 64 MHz with the instruction cache on.
    for (name, cbor) in HOSTILE {
        rprintln!("HOSTILE-START name={}", name);
        let (ok, c) = measure(|| check(cbor));
        rprintln!(
            "CHECK name={} within_limit={} cycles={} stack_bytes={} heap_peak_bytes={}",
            name,
            ok,
            c.cycles,
            c.stack,
            c.heap_peak
        );
        let (out, c) = measure(|| decode(cbor));
        report(name, cbor, &out, &c);
        match &out {
            Ok(json) => {
                rprintln!("HOSTILE-JSON name={} {}", name, json);
            }
            Err(reason) => {
                rprintln!("HOSTILE-REFUSED name={} {}", name, reason);
            }
        }
    }
    rprintln!("DONE");
    drain();
    cortex_m_semihosting::debug::exit(cortex_m_semihosting::debug::EXIT_SUCCESS);
    loop {
        cortex_m::asm::bkpt();
    }
}

fn report(name: &str, cbor: &[u8], out: &Result<String, String>, c: &Cost) {
    rprintln!(
        "MEASURE name={} input_bytes={} output_bytes={} cycles={} stack_bytes={} heap_peak_bytes={} heap_peak_allocator_bytes={} heap_high_water_bytes={} allocations={}",
        name,
        cbor.len(),
        out.as_ref().map_or(0, String::len),
        c.cycles,
        c.stack,
        c.heap_peak,
        c.heap_peak_allocator,
        c.heap_high_water,
        c.allocations
    );
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    rprintln!("PANIC {}", info);
    drain();
    cortex_m_semihosting::debug::exit(cortex_m_semihosting::debug::EXIT_FAILURE);
    loop {
        cortex_m::asm::bkpt();
    }
}

#[cortex_m_rt::exception]
unsafe fn HardFault(frame: &cortex_m_rt::ExceptionFrame) -> ! {
    rprintln!("HARDFAULT {:?}", frame);
    drain();
    cortex_m_semihosting::debug::exit(cortex_m_semihosting::debug::EXIT_FAILURE);
    loop {
        cortex_m::asm::bkpt();
    }
}
