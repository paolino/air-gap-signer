/* STM32H573II: 2 MiB flash in two banks from 0x0800_0000 and 640 KiB of
   contiguous SRAM (SRAM1 256 KiB, SRAM2 64 KiB, SRAM3 320 KiB) from
   0x2000_0000. Source: probe-rs 0.32 target description STM32H573II;
   the flash size is read back from the chip at run time. */
MEMORY
{
  FLASH : ORIGIN = 0x08000000, LENGTH = 2048K
  RAM   : ORIGIN = 0x20000000, LENGTH = 640K
}

/* The stack is the RAM left above the heap and the buffers. 40 KiB is 2.6
   times the deepest stack measured (15,496 bytes, a datum at the 256-level
   nesting limit; deeper transactions are refused before decoding);
   HEAP_BYTES in src/main.rs is sized to leave it. */
ASSERT(_stack_start - _stack_end >= 40K, "less than 40 KiB of RAM left for the stack: reduce HEAP_BYTES")
