//! The bricks of this program, one file each.  **Generated** by `brick-proofs index` from the
//! directory listing: one `pub mod` line and one registry line per file, sorted.  Do not edit by
//! hand; add a file and run the command (or add the two lines: `.gitattributes` merges this file
//! with `merge=union`, so two branches that each add a brick do not conflict).

use crate::kit::BrickProof;

pub mod cbus4;
pub mod clock_enable_div;
pub mod gpio;
pub mod input_sync;
pub mod mmio_decoder;
pub mod port_decoder;
pub mod port_latch;
pub mod read_reg;
pub mod reset_sync;
pub mod ripple_adder;
pub mod rom_image;
pub mod timer;
pub mod vga_timing;

/// Every brick, in file-name order.
#[rustfmt::skip]
pub fn all() -> Vec<Box<dyn BrickProof>> {
    vec![
        Box::new(cbus4::Brick),
        Box::new(clock_enable_div::Brick),
        Box::new(gpio::Brick),
        Box::new(input_sync::Brick),
        Box::new(mmio_decoder::Brick),
        Box::new(port_decoder::Brick),
        Box::new(port_latch::Brick),
        Box::new(read_reg::Brick),
        Box::new(reset_sync::Brick),
        Box::new(ripple_adder::Brick),
        Box::new(rom_image::Brick),
        Box::new(timer::Brick),
        Box::new(vga_timing::Brick),
    ]
}
