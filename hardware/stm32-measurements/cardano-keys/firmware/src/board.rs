//! Clock, instruction cache and panic handling shared by every image.

use embassy_stm32::pac;
use rtt_target::rprintln;

/// System clock: HSI 64 MHz / 16 * 125 / 2 = 250 MHz, voltage scale 0,
/// instruction cache on. Returns the peripherals.
pub fn init() -> embassy_stm32::Peripherals {
    let mut config = embassy_stm32::Config::default();
    {
        use embassy_stm32::rcc::*;
        config.rcc.hsi = Some(HSIPrescaler::DIV1);
        config.rcc.pll1 = Some(Pll {
            source: PllSource::HSI,
            prediv: PllPreDiv::DIV16,
            mul: PllMul::MUL125,
            divp: Some(PllDiv::DIV2),
            divq: None,
            divr: None,
        });
        config.rcc.sys = Sysclk::PLL1_P;
        config.rcc.ahb_pre = AHBPrescaler::DIV1;
        config.rcc.apb1_pre = APBPrescaler::DIV1;
        config.rcc.apb2_pre = APBPrescaler::DIV1;
        config.rcc.apb3_pre = APBPrescaler::DIV1;
        config.rcc.voltage_scale = VoltageScale::Scale0;
    }
    let p = embassy_stm32::init(config);
    pac::ICACHE.cr().modify(|w| w.set_en(true));
    p
}

/// Leave the debugger session with a status `probe-rs run` reports.
pub fn exit(ok: bool) -> ! {
    use cortex_m_semihosting::debug;
    debug::exit(if ok {
        debug::EXIT_SUCCESS
    } else {
        debug::EXIT_FAILURE
    });
    loop {
        cortex_m::asm::bkpt();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    rprintln!("panic: {}", info);
    exit(false)
}

/// Transaction id produced by `known-answer/expected.sh` with cardano-cli
/// 11.7.0.0 (a never-submitted testnet body paying the 0/0 enterprise address).
pub const TXID: [u8; 32] =
    hex32("4f4029791a9ee93aa338b5d8832b9205223015df348c97b9c375aaf2d5845c9c");

pub const fn hex32(s: &str) -> [u8; 32] {
    const fn nib(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("hex"),
        }
    }
    let b = s.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (nib(b[2 * i]) << 4) | nib(b[2 * i + 1]);
        i += 1;
    }
    out
}
