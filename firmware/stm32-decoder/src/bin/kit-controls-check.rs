//! The wiring check and the bounce measurement, for the operator.
//!
//! With nothing pressed every line must read up. Then the screen asks for
//! each control in turn, ten presses each at about one per second; the
//! first press of each is its wiring check (another line closing is named
//! on the screen), all ten are timed. The main loop does nothing but read
//! the three input registers, each reading stamped by the cycle counter, so
//! every edge longer than the loop's period is seen. A transition's bounce
//! runs from its first edge to the last before the line stays unchanged for
//! 25 ms. The screen is redrawn only once a press or a release has settled.
//!
//! ```text
//! LOOP period_cycles=<n>
//! LEVELS idle=ok | idle=down:<letters>
//! STEP <control> count=<n>/10
//! PRESS <control> n=<k> press_edges=<n> press_bounce_us=<µs> release_edges=<n> release_bounce_us=<µs> held_ms=<ms> [drawn_during=press|release]
//! WIRING expected=<control> closed=<letters>
//! ROLLED expected=<control> closed=<letters>   (another contact before letting go: not counted)
//! BOUNCE <control> presses=<n> largest_press_bounce_us=<µs> largest_release_bounce_us=<µs> most_edges=<n>
//! CHECK-DONE
//! ```

#![no_std]
#![no_main]

use cortex_m::peripheral::DWT;
use cortex_m_rt::entry;
use review_display::{Page, BAND_ROWS, WIDTH};
use review_model::{RowMarks, Screen, ScreenKind};
use rtt_target::{rprintln, rtt_init_print};
use stm32_decoder::controls::{self, letters};
use stm32_decoder::panel::Line;
use stm32_decoder::{clock, draw_page, lcd, Band};

/// Unchanged this long, a line has settled.
const QUIET: u32 = 25 * (clock::HZ / 1000);
const PRESSES: u32 = 10;

const CONTROLS: [(&str, u8); 6] = [
    ("Up", panel_input::UP),
    ("Right", panel_input::RIGHT),
    ("Down", panel_input::DOWN),
    ("Left", panel_input::LEFT),
    ("Mode", panel_input::MODE),
    ("Confirm", panel_input::CONFIRM),
];

/// One transition: the levels it settled to, its edges and its bounce.
struct Transition {
    levels: u8,
    edges: u32,
    first: u32,
    bounce: u32,
}

/// Wait for the levels to leave `from`, then follow them until they have
/// been unchanged for [`QUIET`].
fn transition(from: u8) -> Transition {
    let mut last = controls::read_levels();
    while last == from {
        last = controls::read_levels();
    }
    let first = DWT::cycle_count();
    let mut edges = 1;
    let mut at = first;
    loop {
        let now = DWT::cycle_count();
        let levels = controls::read_levels();
        if levels != last {
            last = levels;
            edges += 1;
            at = now;
        } else if now.wrapping_sub(at) >= QUIET {
            return Transition {
                levels: last,
                edges,
                first,
                bounce: at.wrapping_sub(first),
            };
        }
    }
}

/// Follow the levels from `levels` until all are released and settled.
fn released(mut levels: u8) {
    while levels != 0 {
        levels = transition(levels).levels;
    }
}

struct Screen6<'a> {
    band: &'a mut Band,
    refresh: &'a lcd::Refresh,
    page: Page,
}

impl Screen6<'_> {
    /// The header, the six controls (highlighted when down) and a note.
    fn show(&mut self, header: &str, down: u8, note: &str, alarm: bool) {
        let p = &mut self.page;
        p.begin(ScreenKind::Overview);
        p.begin_row(RowMarks {
            header: true,
            ..RowMarks::default()
        });
        p.text(header);
        p.end_row();
        for (name, bit) in CONTROLS {
            p.begin_row(RowMarks {
                selected: down >> bit & 1 == 1,
                ..RowMarks::default()
            });
            p.text(name);
            p.end_row();
        }
        if !note.is_empty() {
            p.begin_row(RowMarks {
                pending: alarm,
                ..RowMarks::default()
            });
            p.text(note);
            p.end_row();
        }
        draw_page(&self.page, self.band, None, self.refresh);
    }
}

fn us(cycles: u32) -> u32 {
    cycles / (clock::HZ / 1_000_000)
}

#[entry]
fn main() -> ! {
    static mut BAND: [u16; WIDTH * BAND_ROWS] = [0; WIDTH * BAND_ROWS];

    rtt_init_print!();
    let mut core = cortex_m::Peripherals::take().unwrap();
    core.DCB.enable_trace();
    DWT::unlock();
    core.DWT.enable_cycle_counter();
    clock::to_250_mhz();
    controls::init_pins();
    let status = lcd::init();
    rprintln!("LCD {:?} expected {:?}", status, lcd::Status::EXPECTED);
    let Ok(refresh) = lcd::calibrate() else {
        rprintln!("REFRESH failed");
        loop {
            cortex_m::asm::wfi();
        }
    };
    let mut screen = Screen6 {
        band: BAND,
        refresh: &refresh,
        page: Page::new(),
    };

    // The loop's period: the time between two readings.
    let t0 = DWT::cycle_count();
    for _ in 0..10_000 {
        core::hint::black_box(controls::read_levels());
    }
    rprintln!(
        "LOOP period_cycles={}",
        DWT::cycle_count().wrapping_sub(t0) / 10_000
    );

    // Nothing pressed: every line up.
    loop {
        let down = controls::read_levels();
        let mut buf = [0; 7];
        if down == 0 {
            rprintln!("LEVELS idle=ok");
            break;
        }
        let shown = letters(down, &mut buf);
        rprintln!("LEVELS idle=down:{}", shown);
        screen.show("Nothing pressed?", down, "Lit rows read down", true);
        let _ = transition(down);
    }

    let mut largest = [(0u32, 0u32, 0u32, 0u32); 6];
    for (i, (name, bit)) in CONTROLS.iter().enumerate() {
        let mut count = 0;
        let mut note = Line::new();
        let mut alarm = false;
        while count < PRESSES {
            let mut header = Line::new();
            let _ = core::fmt::Write::write_fmt(
                &mut header,
                format_args!("Press {} {}/{}", name, count, PRESSES),
            );
            rprintln!("STEP {} count={}/{}", name, count, PRESSES);
            screen.show(header.as_str(), 0, note.as_str(), alarm);
            let mut drawn_during = "";
            if controls::read_levels() != 0 {
                drawn_during = " drawn_during=press";
            }
            let press = transition(0);
            if press.levels != 1 << bit {
                let mut buf = [0; 7];
                let closed = letters(press.levels, &mut buf);
                rprintln!("WIRING expected={} closed={}", name, closed);
                note = Line::new();
                let _ = core::fmt::Write::write_fmt(
                    &mut note,
                    format_args!("{} closed, not {}", closed, name),
                );
                alarm = true;
                released(press.levels);
                continue;
            }
            screen.show(header.as_str(), press.levels, "", false);
            if drawn_during.is_empty() && controls::read_levels() != press.levels {
                drawn_during = " drawn_during=release";
            }
            let release = transition(press.levels);
            if release.levels != 0 {
                // Rolled onto another contact instead of letting go: not a
                // press of this control, and not its bounce.
                let mut buf = [0; 7];
                let closed = letters(release.levels, &mut buf);
                rprintln!("ROLLED expected={} closed={}", name, closed);
                note = Line::new();
                let _ =
                    core::fmt::Write::write_fmt(&mut note, format_args!("{} also closed", closed));
                alarm = true;
                released(release.levels);
                continue;
            }
            count += 1;
            note = Line::new();
            alarm = false;
            rprintln!(
                "PRESS {} n={} press_edges={} press_bounce_us={} release_edges={} release_bounce_us={} held_ms={}{}",
                name,
                count,
                press.edges,
                us(press.bounce),
                release.edges,
                us(release.bounce),
                release.first.wrapping_sub(press.first) / (clock::HZ / 1000),
                drawn_during
            );
            if drawn_during.is_empty() {
                let l = &mut largest[i];
                l.0 += 1;
                l.1 = l.1.max(us(press.bounce));
                l.2 = l.2.max(us(release.bounce));
                l.3 = l.3.max(press.edges.max(release.edges));
            }
        }
    }
    for (i, (name, _)) in CONTROLS.iter().enumerate() {
        let (n, p, r, e) = largest[i];
        rprintln!(
            "BOUNCE {} presses={} largest_press_bounce_us={} largest_release_bounce_us={} most_edges={}",
            name,
            n,
            p,
            r,
            e
        );
    }
    rprintln!("CHECK-DONE");

    // Afterwards: each control highlighted while down, to look again.
    let mut summary = Line::new();
    let worst = largest.iter().map(|l| l.1.max(l.2)).max().unwrap_or(0);
    let _ = core::fmt::Write::write_fmt(&mut summary, format_args!("Done. Worst {} us", worst));
    let mut down = 0;
    loop {
        screen.show(summary.as_str(), down, "", false);
        down = transition(down).levels;
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    rprintln!("PANIC {}", info);
    loop {
        cortex_m::asm::wfi();
    }
}
