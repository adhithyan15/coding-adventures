# board-vm-esp32

Abstract ESP32 target descriptor and HAL adapter for Board VM.

This crate does not configure ESP-IDF, flash firmware, or emulate Xtensa. It
keeps the Board VM runtime portable by describing common ESP32 DevKit-class
board metadata and by adapting a board-specific backend to the generic
`board-vm-runtime` HAL traits.

The first target is `ESP32_DEVKIT_V1`, the common ESP32-WROOM-32 development
board. Its pin table (BVM28, "Pin table"):

| GPIO | Use |
| --- | --- |
| 4, 13, 14, 16-19, 23, 25-27 | input, output, pulls, PWM |
| 21, 22 | the same, and I2C bus 0 |
| 32, 33 | the same, and ADC |
| 34, 35 | input (no pulls), ADC |
| 36, 39 | ADC |
| 2 | output and PWM: the on-board LED |
| 0, 5, 12, 15 | none: strapping pins |
| 1, 3, 6-11 | none: the host link and the flash |

GPIO2 is a strapping pin too: whatever is wired to it must leave it low or
floating at boot. An external pull-up on GPIO12 at reset stops the module
booting, and no software can prevent that.

## Writing a backend

A backend implements `Esp32Backend` and names a slot for each optional
feature. `Present` requires the feature's trait; `Absent` makes the board
refuse the calls:

```rust,ignore
impl Esp32Backend for MyChip {
    type I2c = Present; // needs `impl Esp32I2cBackend for MyChip`
    type Adc = Absent;
    type Pwm = Absent;
    // gpio, sleep and clock methods
}
```

No image drives a chip yet.

Host-side validation:

```sh
cargo test -p board-vm-esp32
```

## The DevKit V1 over lines

`LineBackend<Lines, DevKitV1, I2c, Adc, Pwm>` (from `board-vm-line-backend`) is
the backend a real image uses: the image implements the line traits over a chip
HAL and names the slots it offers. The released image uses `DevKitV1Released`.
Fill the UART ring (`Esp32RxRing`) from the receive interrupt.
