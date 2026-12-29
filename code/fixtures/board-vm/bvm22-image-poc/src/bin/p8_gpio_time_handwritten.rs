//! P8 image: GPIO and time, through a dispatch written by hand with no other arm.
//! See `../p8_hal.rs` and `../../p8.sh`.

#![no_std]
#![no_main]

#[macro_use]
#[path = "../p8_hal.rs"]
mod p8_hal;

p8_image!(board_vm_bvm22_image_poc::handwritten::GpioTimeRuntime<p8_hal::BenchHal, 8>);
