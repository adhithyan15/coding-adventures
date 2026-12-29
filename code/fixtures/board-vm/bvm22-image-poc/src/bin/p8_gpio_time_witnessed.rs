//! P8 image: GPIO and time, through the witnessed dispatch. The HAL implements PWM too; the image does not list it.
//! See `../p8_hal.rs` and `../../p8.sh`.

#![no_std]
#![no_main]

#[macro_use]
#[path = "../p8_hal.rs"]
mod p8_hal;

use board_vm_bvm22_image_poc::features;

features!(image BenchImage for p8_hal::BenchHal: live_vm, gpio, time);

p8_image!(board_vm_bvm22_image_poc::Runtime<BenchImage, 8>);
