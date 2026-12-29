//! How the RP2040 is reading its flash, decoded from two SSI registers.
//!
//! The same arithmetic as `bench_rp2040_flash_hz` in core/bench_flash.h,
//! which the MicroPython build of this board uses:
//!
//! ```text
//! flash clock = clk_sys / BAUDR.SCKDV        (SCKDV 0: clock off)
//! width       = CTRLR0.SPI_FRF, bits 21..22  (0 one line, 1 two, 2 four)
//! ```
//!
//! Pure functions, so check.sh tests them on the host (`rustc --test`).

/// The flash clock in Hz, or 0 ("unknown") if the divider is zero.
pub fn hz(baudr: u32, sys_hz: u32) -> u32 {
    sys_hz.checked_div(baudr & 0xFFFF).unwrap_or(0)
}

/// The data width, as a NUL-terminated string for the C core.
pub fn mode(ctrlr0: u32) -> &'static [u8] {
    match (ctrlr0 >> 21) & 3 {
        0 => b"spi\0",
        1 => b"dual\0",
        2 => b"quad\0",
        _ => b"unknown\0",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_divider_gives_the_clock() {
        assert_eq!(hz(4, 125_000_000), 31_250_000);
        assert_eq!(hz(2, 125_000_000), 62_500_000);
        assert_eq!(hz(0, 125_000_000), 0);
    }

    #[test]
    fn the_frame_format_gives_the_width() {
        assert_eq!(mode(0), b"spi\0");
        assert_eq!(mode(1 << 21), b"dual\0");
        assert_eq!(mode(2 << 21), b"quad\0");
        assert_eq!(mode(3 << 21), b"unknown\0");
    }
}
