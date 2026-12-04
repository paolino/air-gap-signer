//! Size baseline: clock, instruction cache, RTT and exit, no Cardano code.
#![no_std]
#![no_main]

#[path = "../board.rs"]
mod board;

use rtt_target::{rprintln, rtt_init_print, ChannelMode};

#[cortex_m_rt::entry]
fn main() -> ! {
    rtt_init_print!(ChannelMode::BlockIfFull, 4096);
    let _p = board::init();
    rprintln!("baseline={:x}", core::hint::black_box(board::TXID)[0]);
    board::exit(true)
}
