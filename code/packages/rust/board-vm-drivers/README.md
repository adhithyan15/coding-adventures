# board-vm-drivers

Device drivers for Board VM boards, written once, in Rust
([BVM26](../../../specs/BVM26-device-abstractions.md), work items D1 and D2). Every
language is a thin layer over this crate, so every language sends the same
bytes to the board and reports the same integers.

## Where it fits

```text
language layer (Python, Ruby, ...)        no driver code of its own
        |
board-vm-drivers                          drivers, grants, builder, executor
        |  BoardLink: upload, run, RESET_VM     (injected)
   the session protocol  ->  the board's VM  ->  the I2C bus
```

The crate depends only on `board-vm-ir`. It is `no_std`, has no `unsafe`, and
touches no host service: the link and the clock are passed in.

## Use

```rust,ignore
let mut session = Session::new(link, clock, ResourcePlan::new(profile, features),
                               UploadCap::from_board(max_program_bytes, max_frame_payload));
let grant = session.plan_mut().i2c_device(1, 0x76)?;   // one address, once
let mut sensor = Sensor::new(Bme280::new(), grant);
sensor.open(&mut session)?;                            // chip id, calibration
let reading = sensor.read(&mut session)?;
assert_eq!(reading.channel("temperature").unwrap().scale, 100);
```

`profile` is the board's table of pins and bus routes, built by the application
(for example from `board-vm-targets`); `features` is the board's
`board_vm_ir::features::FeatureSet`.

## Grants are not a security boundary

A grant keeps one program from using an address or pin it did not claim. It is
a **host convention, not an isolation boundary**
([BVM26 section 7](../../../specs/BVM26-device-abstractions.md)): the board
protocol is unauthenticated, so whoever can write to the board's link, this
program's `link_mut()` included, has full control of the board. Claims prevent
accidents and are a second layer in front of the board.

`Sensor::close` keeps the address claimed for the life of the session.

Your own I2C part needs no driver here:

```rust,ignore
let device = session.plan_mut().i2c_device(1, 0x18)?;
let tx = BusTransaction::new().read(&[0x05], 2)?;
let bytes = session.transact(&device, &tx)?;
```

## Pin devices

```rust,ignore
let grant = session.plan_mut().pin(PinRef::Number(2), PinMode::Input(Pull::Up))?;
let mut button = Button::new(grant, Active::Low)?;
button.open(&mut session)?;
let pressed = button.read(&mut session)?.value("pressed");   // Some(0) or Some(1)

let grant = session.plan_mut().pin(PinRef::Number(13), PinMode::Output)?;
let options = LedOptions { active: Active::High, load: Load::Indicator,
                           safe_on: false, brightness_permille: None };
let mut led = Led::new(grant, options)?;
led.open(&mut session)?;          // drives the safe level
led.set(&mut session, true)?;     // stays lit after the module has halted
led.close(&mut session)?;         // off, released
```

```rust,ignore
let grant = session.plan_mut().pin(PinRef::Label("A0"), PinMode::Analog)?;
let mut input = Analog::new(grant, Some(3300))?;   // reference_mv
input.open(&mut session)?;
let millivolts = input.read(&mut session)?.value("voltage");
```

**An open actuator reserves the session.** Any other module would release its
pin, so until `close` every other operation is `unsupported_board`.

**`close` it.** Dropping the `Led` or the session releases nothing, and
neither does a lost link: the pin stays as last driven until the board gets a
`RESET_VM`, another upload or run, or restarts. That is why `load = Power` is
refused on every board today.

If the `Led` is gone, or at the end of a program, `session.release_all()`
sends `RESET_VM`, ends the reservation, and leaves every lamp `unknown`.

A failed `close` still closes the lamp and, while the session can speak, lets
go of the pin; to try again, `open` then `close`. Every `set` releases the pin
for a moment before writing it, so a kept output cannot carry a load that must
never drop.

## Parts

| Part | Options | Channels |
| --- | --- | --- |
| `bme280` | none | `temperature` (degC/100), `pressure` (Pa), `humidity` (%RH/1000) |
| `lsm6dsox` | `accel_range_g`, `gyro_range_dps`, `rate_hz` (all required) | `accel_x/y/z` (g/1000), `gyro_x/y/z` (dps/1000), `die_temperature` (degC/100) |
| `button` | `active`; the pull is chosen when the pin is claimed | `pressed` (bool) |
| `analog` | `reference_mv`, unless the board table gives it | `sample` (0..65535), `voltage` (mV) |
| `led` | `active`, `load`, `safe_on`, `brightness_permille` (PWM only) | none: an `ActuatorState` |

## Module sizes

The cap today is 248 bytes. A board whose cap is below a driver's largest module
is refused at `open` (`unsupported_board`). The largest module of each driver, pinned by
`tests/contract.rs`:

| Transaction | bytes |
| --- | --- |
| BME280 chip id / reset and calibration A / calibration B / configure / read | 30 / 92 / 30 / 40 / 92 |
| LSM6DSOX chip id / configure / read | 30 / 72 / 96 |
| button open / read | 16 / 19 |
| analog | 15 |
| LED on GPIO; on PWM (duty under 256 / over) | 19; 16 / 17 |

## What a driver cannot know

A part that goes away in the middle of a read leaves `0xFF` on the pulled-up
data line, with no error. This is caught only in part:

- BME280: caught unless the loss starts at the very last byte (0xFE, the low
  byte of humidity).
- LSM6DSOX: caught only if the loss starts at or before 0x20, so that every
  output byte is `0xFF`.

A BME280 that lost power keeps answering, but has forgotten its humidity
setting: reads fail with `not_ready` until the sensor is opened again. Reading
an LSM6DSOX faster than its `rate_hz` is also `not_ready`.

Register addresses and scale factors are checked against the fake parts only,
until they run on hardware.

## Tests

`cargo test -p board-vm-drivers` runs the built modules on the real
`board-vm-runtime` over the fake parts of `board-vm-fake-peripherals`.
`python3 -B tools/differential.py` regenerates 4000 BME280 cases from the
reference oracle. The command at the top of `tests/transcripts.rs` regenerates
the conformance transcripts; `tests/pin_transcripts.rs` does the same for the
pin devices.

One change to the lamp's code is known not to be caught by any test, because
no caller can see the difference. The code is kept as a guard.

- **`unhold` ignores the pin:** `Session::unhold` clearing the reservation
  whichever pin holds it. Only the holder can be an open lamp with a grant of
  this session, so it is the only one that reaches `unhold`.

A second change was once thought to be the same kind, and is not: **`not_driven`
without reset success**, `Led::learn` claiming a release after an error answer
even when `session.abandon()` failed. `state` still says `unknown`, because the
session is unsafe, but `confirmed_ms` moves, and a test pins that.
