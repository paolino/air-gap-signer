//! Size of signing with a stored extended key (no phrase, no derivation).
//! The key is the public cardano-addresses test vector addr_xsk 0/0.
#![no_std]
#![no_main]

#[path = "../board.rs"]
mod board;

use cardano_key_core::XPrv;
use core::hint::black_box;
use rtt_target::{rprintln, rtt_init_print, ChannelMode};

static KEY: XPrv = XPrv {
    kl: board::hex32("b813a62becba674d8e29ce907ee3533f622d41e155768d58793cbad373e1a45e"),
    kr: board::hex32("47f9d20ab7f78b023a2cf363c2217400a8c658dfd1c8057c4f62b6f6746d1c41"),
    cc: board::hex32("dd75e154da417becec55cdd249327454138f082110297d5e87ab25e15fad150f"),
};

#[cortex_m_rt::entry]
fn main() -> ! {
    rtt_init_print!(ChannelMode::BlockIfFull, 4096);
    let _p = board::init();
    let sig = black_box(&KEY).sign(black_box(&board::TXID));
    rprintln!("sign-only.signature.first-byte={:02x}", sig[0]);
    board::exit(true)
}
