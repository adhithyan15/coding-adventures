# board-vm-drivers

Sensor drivers for Board VM boards, written once, in Rust
([BVM26](../../../specs/BVM26-device-abstractions.md), work item D1). Every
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

## Parts

| Part | Options | Channels |
| --- | --- | --- |
| `bme280` | none | `temperature` (degC/100), `pressure` (Pa), `humidity` (%RH/1000) |
| `lsm6dsox` | `accel_range_g`, `gyro_range_dps`, `rate_hz` (all required) | `accel_x/y/z` (g/1000), `gyro_x/y/z` (dps/1000), `die_temperature` (degC/100) |

## Module sizes

The cap today is 248 bytes. A board whose cap is below a driver's largest module
is refused at `open` (`unsupported_board`). The largest module of each driver, pinned by
`tests/contract.rs`:

| Transaction | bytes |
| --- | --- |
| BME280 chip id / reset and calibration A / calibration B / configure / read | 30 / 92 / 30 / 40 / 92 |
| LSM6DSOX chip id / configure / read | 30 / 72 / 96 |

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
the conformance transcripts.
