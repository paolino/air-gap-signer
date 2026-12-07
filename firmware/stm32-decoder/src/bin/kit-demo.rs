//! The kit's demo: one transaction's review on the display, paged with the
//! kit's controls (a five-way switch and two buttons on CN15) by the Pi
//! demo's own loop (`panel_input::replay::review_demo`): up and down move,
//! right opens, left goes back, Confirm accepts; at the end a message, and
//! any control starts the review again. Built with `STM32_KIT_PIN`, it
//! first runs the Pi's PIN practice trial (nine moves, then the same nine).
//! The transaction is compiled in and chosen when building
//! (`STM32_KIT_DEMO`, `just stm32-kit-demo <name> [pin]`).
//!
//! Over the debug channel, while the review is paged (never during the
//! PIN, which reports counts only):
//!
//! ```text
//! REVIEW-TEXT <the review's JSON text>
//! REVIEW-START now=<ms> levels=<letters>
//! TRACE <ms> <letters>         each change of the controls, as taken
//! EVENT <ms> <event>           each event and outcome
//! ```

#![no_std]
#![no_main]

use cardano_tx::{Workspace, MAX_TX_BYTES, REVIEW_MAX};
use cortex_m::peripheral::DWT;
use cortex_m_rt::entry;
use panel_input::lines::Source;
use panel_input::replay::{practice_trial, review_demo, Feed, Happened, Observer};
use review_display::{BAND_ROWS, COLS, ROWS, WIDTH};
use review_model::state_bytes;
use rtt_target::{rprintln, rtt_init, ChannelMode};
use stm32_decoder::controls::{self, letters, BoardChanges};
use stm32_decoder::panel::LcdPanel;
use stm32_decoder::{clock, lcd, review_text};

include!(concat!(env!("OUT_DIR"), "/inputs.rs"));
include!(concat!(env!("OUT_DIR"), "/demo.rs"));

/// Prints each review event and outcome.
struct Events;

impl Observer for Events {
    fn happened(&mut self, at: u32, what: Happened) {
        match what {
            Happened::Button(e) => {
                rprintln!("EVENT {} {:?}", at, e);
            }
            Happened::Outcome(o) => {
                rprintln!("EVENT {} {:?}", at, o);
            }
            _ => {}
        }
    }
}

/// Prints the PIN trial's counts, never its moves.
struct Counts;

impl Observer for Counts {
    fn happened(&mut self, at: u32, what: Happened) {
        match what {
            Happened::Progress(n) => {
                rprintln!("PIN {} progress {}", at, n);
            }
            Happened::Restart => {
                rprintln!("PIN {} restart", at);
            }
            Happened::Complete => {
                rprintln!("PIN {} complete", at);
            }
            Happened::Match => {
                rprintln!("PIN {} match", at);
            }
            _ => {}
        }
    }
}

#[entry]
fn main() -> ! {
    static mut RECEIVE_BUFFER: [u8; MAX_TX_BYTES] = [0; MAX_TX_BYTES];
    static mut WORKSPACE: Workspace = Workspace::new();
    static mut REVIEW_TEXT: [u8; REVIEW_MAX] = [0; REVIEW_MAX];
    static mut BITS: [u8; state_bytes(REVIEW_MAX)] = [0; state_bytes(REVIEW_MAX)];
    static mut BAND: [u16; WIDTH * BAND_ROWS] = [0; WIDTH * BAND_ROWS];

    // Nothing waits on the debug channel: with no debugger attached, what
    // does not fit is dropped.
    let channels = rtt_init! {
        up: { 0: { size: 16384, mode: ChannelMode::NoBlockSkip, name: "Terminal" } }
    };
    rtt_target::set_print_channel(channels.up.0);
    let mut core = cortex_m::Peripherals::take().unwrap();
    core.DCB.enable_trace();
    DWT::unlock();
    core.DWT.enable_cycle_counter();
    clock::to_250_mhz();
    controls::init_pins();
    let status = lcd::init();
    rprintln!("LCD {:?} expected {:?}", status, lcd::Status::EXPECTED);
    let refresh = lcd::calibrate();
    rprintln!("REFRESH {:?}", refresh);
    let Ok(refresh) = refresh else { idle() };

    let tx = INPUTS
        .iter()
        .find(|(name, _)| *name == DEMO)
        .map(|(_, tx)| *tx);
    let Some(text) = tx.and_then(|tx| review_text(tx, RECEIVE_BUFFER, WORKSPACE, REVIEW_TEXT))
    else {
        rprintln!("DEMO {} has no review", DEMO);
        idle()
    };
    rprintln!("DEMO {} pin_trial={}", DEMO, PIN_TRIAL);

    let levels = controls::sample_pins();
    controls::start_sampler(&mut core.SYST);
    let mut source = Source::new(
        BoardChanges {
            end: None,
            log: false,
        },
        levels,
        0,
    );
    let mut panel = LcdPanel::new(BAND, &refresh);
    if PIN_TRIAL {
        let _ = practice_trial(&mut source, Feed::Changes, &mut panel, &mut Counts);
        source.clear();
        controls::clear();
    }
    for line in text.split('\n') {
        rprintln!("REVIEW-TEXT {}", line);
    }
    // Where a host replay of the paging resumes: the source's clock, the
    // levels after the last change it took, and every change it already
    // holds; from here on each change is printed as it is taken.
    let mut buf = [0; 7];
    rprintln!(
        "REVIEW-START now={} levels={}",
        source.now_ms(),
        letters(source.taken(), &mut buf)
    );
    for c in source.held() {
        rprintln!("TRACE {} {}", c.at, letters(c.levels, &mut buf));
    }
    source.changes().log = true;
    let bits = &mut BITS[..state_bytes(text.len())];
    let stop = review_demo(&mut source, text, COLS, ROWS, bits, &mut panel, &mut Events);
    rprintln!("DEMO {} refused by the review: {:?}", DEMO, stop.err());
    idle()
}

fn idle() -> ! {
    loop {
        cortex_m::asm::wfi();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    rprintln!("PANIC {}", info);
    idle()
}
