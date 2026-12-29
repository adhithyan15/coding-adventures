---
category: Testing & coverage
---

# Flash settings must be read back, not taken from config

The Board VM Pico image booted with `BOOT_LOADER_GENERIC_03H`, chosen as the
safe, generic second stage. Its source says `clk_sys / 4`, but the
`rp2040-boot2` crate builds every stage with `PICO_FLASH_SPI_CLKDIV=2`, so the
board read flash with command `03h` at 62.5 MHz. The chip allows 50 MHz for
`03h`: a shipped image was out of specification, and nothing said so. The
benchmark then recorded 31.25 MHz from the source and slowed MicroPython to
match the figure that was wrong.

Do: read clock and read mode back from the hardware, put them on the boot
line, and fail a run whose build record disagrees. Check the read command's
clock limit against the value read back, not the value intended. Prefer the
board's stock second stage (W25Q080 on the Pico) to a generic one.
