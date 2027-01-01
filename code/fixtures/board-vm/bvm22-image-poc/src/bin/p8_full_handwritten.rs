//! P8 image: GPIO, time and PWM, through a dispatch written by hand with every arm unguarded.
//! See `../p8_hal.rs` and `../../p8.sh`.

#![no_std]
#![no_main]

#[macro_use]
#[path = "../p8_hal.rs"]
mod p8_hal;

p8_image!(board_vm_bvm22_image_poc::handwritten::FullRuntime<p8_hal::BenchHal, 8>);
