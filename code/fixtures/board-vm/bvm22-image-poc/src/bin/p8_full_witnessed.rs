//! P8 image: GPIO, time and PWM, through the witnessed dispatch.
//! See `../p8_hal.rs` and `../../p8.sh`.

#![no_std]
#![no_main]

#[macro_use]
#[path = "../p8_hal.rs"]
mod p8_hal;

use board_vm_bvm22_image_poc::features;

features!(image BenchImage for p8_hal::BenchHal: live_vm, gpio, time, pwm);

p8_image!(board_vm_bvm22_image_poc::Runtime<BenchImage, 8>);
