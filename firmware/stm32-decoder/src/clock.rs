//! The system clock: 250 MHz from the internal 64 MHz oscillator through
//! PLL1 (divide by 16, multiply by 125, divide by 2), voltage scale 0,
//! five flash wait states, instruction cache on: the setting the
//! key-signing firmware measured on this board. Register addresses and
//! fields from RM0481 (non-secure aliases); the order is RM0481's: raise
//! the voltage, then the wait states, then the frequency.

use crate::{modify32, read32, write32};

/// The processor clock this module sets, in hertz.
pub const HZ: u32 = 250_000_000;

pub const RCC_CR: usize = 0x4402_0c00;
pub const RCC_CFGR1: usize = 0x4402_0c1c;
pub const RCC_PLL1CFGR: usize = 0x4402_0c28;
pub const RCC_PLL1DIVR: usize = 0x4402_0c34;
pub const PWR_VOSCR: usize = 0x4402_0810;
pub const PWR_VOSSR: usize = 0x4402_0814;
pub const FLASH_ACR: usize = 0x4002_2000;
pub const ICACHE_CR: usize = 0x4003_0400;
const ICACHE_SR: usize = 0x4003_0404;

/// Raise the clock from reset to [`HZ`].
pub fn to_250_mhz() {
    // The instruction cache on, the internal oscillator undivided (32 to
    // 64 MHz): within the reset voltage scale and wait states.
    while read32(ICACHE_SR) & 1 != 0 {}
    write32(ICACHE_CR, read32(ICACHE_CR) | 1);
    modify32(RCC_CR, 0b11 << 3, 0);
    while read32(RCC_CR) & (1 << 5) == 0 {}

    // Voltage scale 0, and wait until it is applied.
    modify32(PWR_VOSCR, 0b11 << 4, 0b11 << 4);
    while read32(PWR_VOSSR) & ((1 << 3) | (1 << 13)) != (1 << 3) | (1 << 13) {}

    // Five wait states, programming delay 2 (RM0481 table 48, 210 to
    // 250 MHz at voltage scale 0); read back until both are in force.
    modify32(FLASH_ACR, 0x3f, 5 | (2 << 4));
    while read32(FLASH_ACR) & 0x3f != 5 | (2 << 4) {}

    // PLL1: the internal oscillator (source 1), divided by 16 to 4 MHz
    // (input range 2: 4 to 8 MHz), the wide oscillator range (500 MHz),
    // output P enabled; times 125 (N - 1 = 124), P divides by 2 (P - 1 =
    // 1), Q and R by 2 and unused.
    write32(RCC_PLL1CFGR, 1 | (2 << 2) | (16 << 8) | (1 << 16));
    write32(RCC_PLL1DIVR, 124 | (1 << 9) | (1 << 16) | (1 << 24));
    modify32(RCC_CR, 1 << 24, 1 << 24);
    while read32(RCC_CR) & (1 << 25) == 0 {}

    // The system clock from PLL1's P output.
    modify32(RCC_CFGR1, 0b111, 3);
    while (read32(RCC_CFGR1) >> 3) & 0b111 != 3 {}
}
