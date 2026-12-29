---
category: Testing & coverage
---

# A build record that states a hardware setting from the source is a claim until the board reads it back

The Board VM benchmark recorded its Pico image's flash clock as 31.25 MHz,
from the second-stage boot loader's source (`boot2_generic_03h.S` defines
`PICO_FLASH_SPI_CLKDIV 4` if nothing else does), and built MicroPython to
match. The board read 62.5 MHz: the `rp2040-boot2` crate's `build.rs` passes
`-DPICO_FLASH_SPI_CLKDIV=2`. Only the readback, and a sweep that refuses a
board whose readback differs from the image's record, caught it.

Do: read clocks and modes from the hardware, put them on the boot line, and
fail a run whose record disagrees. A default in a source file is not the
value a build used; check the build's own flags too.
