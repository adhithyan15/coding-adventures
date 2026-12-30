//! The bricks of this program, one file each.  **Generated** by `brick-proofs index` from the
//! directory listing: one `pub mod` line and one registry line per file, sorted.  Do not edit by
//! hand; add a file and run the command (or add the two lines: `.gitattributes` merges this file
//! with `merge=union`, so two branches that each add a brick do not conflict).

use crate::kit::BrickProof;

pub mod decoder;
pub mod decrementer;
pub mod equal;
pub mod full_adder;
pub mod gpio;
pub mod incrementer;
pub mod input_sync;
pub mod is_zero;
pub mod mux_tree;
pub mod port_latch;
pub mod read_reg;
pub mod ripple_adder;
pub mod rom_image;
pub mod subtractor;
pub mod vga_timing;

/// Every brick, in file-name order.
#[rustfmt::skip]
pub fn all() -> Vec<Box<dyn BrickProof>> {
    vec![
        Box::new(decoder::Brick),
        Box::new(decrementer::Brick),
        Box::new(equal::Brick),
        Box::new(full_adder::Brick),
        Box::new(gpio::Brick),
        Box::new(incrementer::Brick),
        Box::new(input_sync::Brick),
        Box::new(is_zero::Brick),
        Box::new(mux_tree::Brick),
        Box::new(port_latch::Brick),
        Box::new(read_reg::Brick),
        Box::new(ripple_adder::Brick),
        Box::new(rom_image::Brick),
        Box::new(subtractor::Brick),
        Box::new(vga_timing::Brick),
    ]
}
