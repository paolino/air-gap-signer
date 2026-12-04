//! Size of the whole software path: phrase, CIP-3 master key, CIP-1852
//! derivation, signature.
#![no_std]
#![no_main]

#[path = "../board.rs"]
mod board;

use cardano_key_core::{entropy_from_phrase, master_from_entropy, vectors, HARDENED};
use core::hint::black_box;
use rtt_target::{rprintln, rtt_init_print, ChannelMode};

#[cortex_m_rt::entry]
fn main() -> ! {
    rtt_init_print!(ChannelMode::BlockIfFull, 4096);
    let _p = board::init();
    let mut e = [0u8; 32];
    let n = entropy_from_phrase(black_box(vectors::GOLDEN_PHRASE), &mut e).unwrap();
    let root = master_from_entropy(&e[..n], b"");
    let k = root.derive_path(&[1852 | HARDENED, 1815 | HARDENED, HARDENED, 0, 0]);
    let sig = k.sign(black_box(&board::TXID));
    rprintln!("phrase-to-signature.signature.first-byte={:02x}", sig[0]);
    board::exit(true)
}
