//! The kit's demo: at power-on, the first page of one transaction's review
//! on the display, drawn as the Pi draws it; then it waits. The
//! transaction is compiled in and chosen when building (`STM32_KIT_DEMO`,
//! `just stm32-kit-demo <name>`).

#![no_std]
#![no_main]

use cardano_tx::{Workspace, MAX_TX_BYTES, REVIEW_MAX};
use cortex_m_rt::entry;
use review_display::{Page, BAND_ROWS, COLS, ROWS, WIDTH};
use review_model::{state_bytes, Review};
use rtt_target::{rprintln, rtt_init_print};
use stm32_decoder::{clock, draw_page, lcd, review_text};

include!(concat!(env!("OUT_DIR"), "/inputs.rs"));
include!(concat!(env!("OUT_DIR"), "/demo.rs"));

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

    let tx = INPUTS
        .iter()
        .find(|(name, _)| *name == DEMO)
        .map(|(_, tx)| *tx);
    let mut page = Page::new();
    match tx.and_then(|tx| review_text(tx, RECEIVE_BUFFER, WORKSPACE, REVIEW_TEXT)) {
        Some(text) => match Review::new(text, COLS, ROWS, BITS) {
            Ok(review) => review.view(&mut page),
            Err(_) => {
                rprintln!("DEMO {} refused by the review", DEMO);
            }
        },
        None => {
            rprintln!("DEMO {} has no review", DEMO);
        }
    }
    draw_page(&page, BAND, None);
    rprintln!("DEMO {} first page drawn, {} rows", DEMO, page.rows());
    loop {
        cortex_m::asm::wfi();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    rprintln!("PANIC {}", info);
    loop {
        cortex_m::asm::wfi();
    }
}
