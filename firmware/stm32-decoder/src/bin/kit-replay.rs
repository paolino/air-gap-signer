//! Switch traces replayed on the kit, for comparison with the host's
//! transcript (`scripts/compare-replay.sh`):
//!
//! ```text
//! PASS1 REPLAY …      the shared code on the M33, the trace given at once
//! PASS2 REPLAY …      the demo's loops in real time: the SysTick sampler
//!                     reads the trace instead of the pins, every page drawn
//! PASS2-STATS …       queue depth, changes lost, time per event, stack
//! MASKED REPLAY …     the drawing control: the sampler reads nothing while
//!                     a page is drawn; each such trace must differ
//! SECRECY-BEGIN …     the PIN pair, plain and with two leaking controls
//! RESIDUE …           what a PIN entry leaves in memory
//! REPLAY-DONE
//! ```

#![no_std]
#![no_main]

use cortex_m::peripheral::DWT;
use cortex_m_rt::entry;
use panel_input::lines::Source;
use panel_input::replay::{
    each_trace, parse_traces, replay, Feed, Kind, NoPanel, Quiet, Setting, Trace, SAMPLE_REVIEW,
    TRACE_FILES,
};
use review_display::{BAND_ROWS, COLS, ROWS, WIDTH};
use review_model::state_bytes;
use rtt_target::{rprint, rprintln, rtt_init, ChannelMode};
use stm32_decoder::controls::{self, BoardChanges};
use stm32_decoder::panel::{EventClock, LcdPanel, Line};
use stm32_decoder::{clock, lcd, stack};

/// The debug channel as a writer.
struct Rtt;

impl core::fmt::Write for Rtt {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        rprint!("{}", s);
        Ok(())
    }
}

const SETTING: Setting = Setting {
    review: SAMPLE_REVIEW,
    cols: COLS,
    rows: ROWS,
    feed: Feed::Changes,
};

fn find(name: &str) -> Option<Trace<'static>> {
    TRACE_FILES
        .iter()
        .flat_map(|f| parse_traces(f))
        .flatten()
        .find(|t| t.name == name)
}

/// The controls a real-time replay can run with.
#[derive(Clone, Copy, Default)]
struct How {
    /// The screen shows the last move (the secrecy control).
    leak: bool,
    /// Each change is printed (the secrecy control).
    log: bool,
    /// Each page's drawing time is printed.
    report_draws: bool,
}

/// What one real-time replay showed.
struct Shown {
    drawn: u64,
}

/// Replay `trace` in real time through the demo's loops, the panel
/// drawing every page; `prefix` starts its line.
fn real_time(
    prefix: &str,
    trace: &Trace,
    bits: &mut [u8],
    band: &mut stm32_decoder::Band,
    refresh: &lcd::Refresh,
    how: How,
) -> Shown {
    controls::sample_trace(trace);
    let mut source = Source::new(
        BoardChanges {
            end: Some(trace.end),
            log: how.log,
        },
        0,
        0,
    );
    let mut panel = LcdPanel::new(band, refresh);
    panel.leak = how.leak;
    panel.report_draws = how.report_draws;
    let mut out = Rtt;
    rprint!("{} ", prefix);
    let _ = replay(
        trace,
        &mut source,
        &SETTING,
        bits,
        &mut panel,
        &mut EventClock,
        &mut out,
    );
    let (deepest, lost) = controls::queue_stats();
    let mut label = Line::new();
    let _ = trace.write_label(&mut label);
    rprintln!(
        "{}-STATS {} queue_deepest={} lost={} source_overflow={} source_deepest={} pages={} slowest_draw_cycles={} slowest_event_cycles={} tear_crossings={} tear_min_margin_rows={}",
        prefix,
        label.as_str(),
        deepest,
        lost,
        source.overflow(),
        source.deepest(),
        panel.pages,
        panel.slowest_draw,
        panel.slowest_event,
        panel.crossings,
        panel.min_margin
    );
    for &(from, to, cycles) in &panel.draws[..panel.draws_kept] {
        rprintln!(
            "DRAWTIME {} from_ms={} to_ms={} cycles={}",
            label.as_str(),
            from,
            to,
            cycles
        );
    }
    if trace.kind == Kind::Pin {
        let (queue, trace_copy) = controls::residue();
        rprintln!(
            "RESIDUE {} queue={} source={} trace_copy={}",
            label.as_str(),
            queue,
            source.residue(),
            trace_copy
        );
    }
    controls::sample_nothing();
    Shown {
        drawn: panel.drawn.0,
    }
}

#[entry]
fn main() -> ! {
    static mut BAND: [u16; WIDTH * BAND_ROWS] = [0; WIDTH * BAND_ROWS];
    static mut BITS: [u8; state_bytes(SAMPLE_REVIEW.len())] = [0; state_bytes(SAMPLE_REVIEW.len())];

    let channels = rtt_init! {
        up: { 0: { size: 16384, mode: ChannelMode::BlockIfFull, name: "Terminal" } }
    };
    rtt_target::set_print_channel(channels.up.0);
    let mut core = cortex_m::Peripherals::take().unwrap();
    core.DCB.enable_trace();
    DWT::unlock();
    core.DWT.enable_cycle_counter();
    clock::to_250_mhz();
    let status = lcd::init();
    rprintln!("LCD {:?} expected {:?}", status, lcd::Status::EXPECTED);
    let Ok(refresh) = lcd::calibrate() else {
        rprintln!("REFRESH failed");
        stop(false);
    };
    controls::sample_nothing();
    controls::start_sampler(&mut core.SYST);

    // Pass 1: the shared code on the M33, each trace given at once.
    stack::paint();
    let sp = cortex_m::register::msp::read() as usize;
    let mut slowest = 0u32;
    let parsed = each_trace(|trace| {
        let t0 = DWT::cycle_count();
        let mut source = Source::new(trace.replayed(), 0, 0);
        rprint!("PASS1 ");
        let _ = replay(
            trace,
            &mut source,
            &SETTING,
            BITS,
            &mut NoPanel,
            &mut Quiet,
            &mut Rtt,
        );
        slowest = slowest.max(DWT::cycle_count().wrapping_sub(t0));
    });
    rprintln!(
        "PASS1-DONE parsed={} slowest_trace_cycles={} stack_bytes={}",
        parsed.is_ok(),
        slowest,
        sp - stack::deepest_write()
    );

    // Pass 2: the demo's loops in real time, every page drawn.
    stack::paint();
    let sp = cortex_m::register::msp::read() as usize;
    let _ = each_trace(|trace| {
        real_time("PASS2", trace, BITS, BAND, &refresh, How::default());
    });
    rprintln!("PASS2-DONE stack_bytes={}", sp - stack::deepest_write());

    // The drawing control: the sampler reads nothing while a page is
    // drawn; the traces built to need the drawing must then differ.
    let _ = each_trace(|trace| {
        if trace.name.starts_with("drawing-") {
            controls::MASK_WHILE_DRAWING.store(true, core::sync::atomic::Ordering::Relaxed);
            real_time(
                "MASKED",
                trace,
                BITS,
                BAND,
                &refresh,
                How {
                    report_draws: true,
                    ..How::default()
                },
            );
            controls::MASK_WHILE_DRAWING.store(false, core::sync::atomic::Ordering::Relaxed);
        }
    });

    // The PIN pair: plain, then with a screen that shows the last move,
    // then with the changes logged. Plain must not tell the two apart; the
    // two controls must.
    for (variant, leak, log) in [
        ("plain", false, false),
        ("screen-leak", true, false),
        ("trace-log", false, true),
    ] {
        for name in ["secrecy-a", "secrecy-b"] {
            let Some(trace) = find(name) else {
                rprintln!("SECRECY-MISSING {}", name);
                continue;
            };
            rprintln!("SECRECY-BEGIN {} {}", variant, name);
            let shown = real_time(
                "SECRECY",
                &trace,
                BITS,
                BAND,
                &refresh,
                How {
                    leak,
                    log,
                    report_draws: false,
                },
            );
            rprintln!("DRAWN {:016x}", shown.drawn);
            rprintln!("SECRECY-END {} {}", variant, name);
        }
    }

    // The residue scan can see residue: a queue still holding a trace's
    // changes.
    if let Some(trace) = find("secrecy-a") {
        controls::sample_trace(&trace);
        while controls::wall() < 1_000 {}
        let (queue, _) = controls::residue();
        rprintln!("RESIDUE-CONTROL queue={}", queue);
        controls::sample_nothing();
        let (queue, trace_copy) = controls::residue();
        rprintln!("RESIDUE-CLEARED queue={} trace_copy={}", queue, trace_copy);
    }

    rprintln!("REPLAY-DONE");
    stop(true);
}

/// End the run under the debugger: let the channel drain, then exit.
fn stop(success: bool) -> ! {
    let start = DWT::cycle_count();
    while DWT::cycle_count().wrapping_sub(start) < clock::HZ {}
    cortex_m_semihosting::debug::exit(if success {
        cortex_m_semihosting::debug::EXIT_SUCCESS
    } else {
        cortex_m_semihosting::debug::EXIT_FAILURE
    });
    loop {
        cortex_m::asm::bkpt();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    rprintln!("PANIC {}", info);
    stop(false);
}
