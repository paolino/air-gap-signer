//! The kit's demo: at power-on, one transaction's review on the display,
//! drawn as the Pi draws it, walking itself until the buttons of issue 73
//! exist: the full walk of `review_model::walk` (every row, page and
//! group, accepting and undoing), one press every two seconds, over and
//! over. Each page is written as the panel's refresh passes the last shown
//! row, 239, and its margin ahead of the refresh reported over the debug
//! channel. The
//! transaction is compiled in and chosen when building (`STM32_KIT_DEMO`,
//! `just stm32-kit-demo <name>`).

#![no_std]
#![no_main]

use cardano_tx::{Workspace, MAX_TX_BYTES, REVIEW_MAX};
use cortex_m_rt::entry;
use review_display::{Page, BAND_ROWS, COLS, ROWS, WIDTH};
use review_model::walk::{every_scenario, Observer, Scenario, Step};
use review_model::{state_bytes, Outcome, Review, UnreadPage};
use rtt_target::{rprintln, rtt_init_print};
use stm32_decoder::{clock, draw_page, lcd, review_text, spin, Band};

include!(concat!(env!("OUT_DIR"), "/inputs.rs"));
include!(concat!(env!("OUT_DIR"), "/demo.rs"));

/// Draws each page of the full walk, two seconds apart.
struct Show<'b> {
    band: &'b mut Band,
    refresh: &'b lcd::Refresh,
    page: Page,
    scenario: Option<Scenario>,
    pages: u32,
}

impl Observer for Show<'_> {
    fn start(&mut self, scenario: Scenario) {
        self.scenario = Some(scenario);
    }

    fn after(
        &mut self,
        review: &Review,
        step: Step,
        outcome: Outcome,
        unread: Option<&UnreadPage>,
    ) {
        if self.scenario != Some(Scenario::Full) {
            return;
        }
        match unread {
            Some(p) => review.unread_view(p, &mut self.page),
            None => review.view(&mut self.page),
        }
        let tear = draw_page(&self.page, self.band, None, self.refresh);
        self.pages += 1;
        rprintln!(
            "PAGE {} {:?} {:?} tear_crossings={} tear_min_margin_rows={} wait_cycles={} no_signal={} counter_glitches={}",
            self.pages,
            step,
            outcome,
            tear.crossings,
            tear.min_margin,
            tear.waited,
            tear.no_signal,
            lcd::GLITCHES.load(core::sync::atomic::Ordering::Relaxed)
        );
        spin(2 * clock::HZ);
    }
}

#[entry]
fn main() -> ! {
    static mut RECEIVE_BUFFER: [u8; MAX_TX_BYTES] = [0; MAX_TX_BYTES];
    static mut WORKSPACE: Workspace = Workspace::new();
    static mut REVIEW_TEXT: [u8; REVIEW_MAX] = [0; REVIEW_MAX];
    static mut BITS: [u8; state_bytes(REVIEW_MAX)] = [0; state_bytes(REVIEW_MAX)];
    static mut BAND: [u16; WIDTH * BAND_ROWS] = [0; WIDTH * BAND_ROWS];

    rtt_init_print!();
    let mut core = cortex_m::Peripherals::take().unwrap();
    core.DCB.enable_trace();
    cortex_m::peripheral::DWT::unlock();
    core.DWT.enable_cycle_counter();
    clock::to_250_mhz();
    let status = lcd::init();
    rprintln!("LCD {:?} expected {:?}", status, lcd::Status::EXPECTED);
    let refresh = lcd::calibrate();
    rprintln!("REFRESH {:?}", refresh);
    let Ok(refresh) = refresh else {
        loop {
            cortex_m::asm::wfi();
        }
    };

    let tx = INPUTS
        .iter()
        .find(|(name, _)| *name == DEMO)
        .map(|(_, tx)| *tx);
    let Some(text) = tx.and_then(|tx| review_text(tx, RECEIVE_BUFFER, WORKSPACE, REVIEW_TEXT))
    else {
        rprintln!("DEMO {} has no review", DEMO);
        loop {
            cortex_m::asm::wfi();
        }
    };
    rprintln!("DEMO {}", DEMO);
    let mut show = Show {
        band: BAND,
        refresh: &refresh,
        page: Page::new(),
        scenario: None,
        pages: 0,
    };
    loop {
        if every_scenario(
            text,
            COLS,
            ROWS,
            BITS,
            1,
            review_model::walk::BOARD,
            &mut show,
        )
        .is_err()
        {
            rprintln!("DEMO {} refused by the review", DEMO);
            loop {
                cortex_m::asm::wfi();
            }
        }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    rprintln!("PANIC {}", info);
    loop {
        cortex_m::asm::wfi();
    }
}
