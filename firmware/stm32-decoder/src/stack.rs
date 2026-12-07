//! How deep the stack went: paint the unused stack, run, find the deepest
//! word overwritten.

/// Word written over the unused stack so that the deepest write shows.
pub const PAINT: u32 = 0xC0DE_CAFE;

extern "C" {
    /// Lowest address of the stack, set by the cortex-m-rt linker script.
    static mut _stack_end: u32;
}

/// Fill the stack below the caller's frame with [`PAINT`].
#[inline(never)]
pub fn paint() {
    let bottom = core::ptr::addr_of_mut!(_stack_end) as usize;
    // Leave a margin under this function's own frame.
    let top = cortex_m::register::msp::read() as usize - 256;
    let mut p = bottom;
    while p < top {
        unsafe { core::ptr::write_volatile(p as *mut u32, PAINT) };
        p += 4;
    }
}

/// The lowest stack address written since [`paint`].
pub fn deepest_write() -> usize {
    let mut p = core::ptr::addr_of_mut!(_stack_end) as usize;
    while unsafe { core::ptr::read_volatile(p as *const u32) } == PAINT {
        p += 4;
    }
    p
}
