# BVM28 — Hardware backends for the ESP32 DevKit V1 and the Raspberry Pi Pico

Issue [#24249](https://github.com/adhithyan15/coding-adventures/issues/24249),
part of #24180. **Status: plan. Nothing here is built.** It does the work that
BVM26 calls PT1 (Pico) and PT2 (ESP32), plus the GPIO and protocol image both
boards still lack. BVM26 is on branch `claude/bvm26-f2` and is not merged.

The ESP32 comes first, then the Pico.

## The problem

`board-vm-esp32` and `board-vm-pico` each define a backend trait, a pin table
and a HAL that checks every pin against that table. No code implements either
trait on a chip, so no image exists and nothing drives a pin.

## Crate layout

Three floors. Only the top one needs the Xtensa compiler.

```text
 board-vm-esp32            (exists; host)  pin table, backend traits, Esp32Board<B>
        ▲
 board-vm-esp32-firmware   (exists; host)  Esp32HwBackend<L>: every decision,
        ▲                                  over narrow "line" traits; the server
 board-vm-esp32-devkit-v1  (new; xtensa)   the line traits over esp-hal, UART0, main
```

| Crate | Holds | Tested |
| --- | --- | --- |
| `board-vm-esp32` | The pin table; `Esp32Backend` plus one trait per feature; `Esp32Board<B>` | host, in the workspace |
| `board-vm-esp32-firmware` | `Esp32HwBackend<L>`: latch order, releases, channel allocation, ADC scaling, I²C error mapping and recovery, time bounds | host, in the workspace, over fakes |
| `board-vm-esp32-devkit-v1` | Register access only: each line trait over esp-hal; the UART stream; the entry point | built by hand on a machine with the toolchain |

The new crate has its own `[workspace]` and `Cargo.lock`, so esp-hal never
enters the main workspace's lock file. It must hold no decision: a branch in it
is untested code, so it belongs a floor down.

### Backend traits

The pattern is the Uno R4's (`board-vm-uno-r4/src/backend.rs`, BVM22a):

```rust
pub trait Esp32Backend: Sized {          // gpio, sleep, now, release_gpio: as today
    type I2c: I2cSlot<Self>;             // Present or Absent, no default
    type Adc: AdcSlot<Self>;
    type Pwm: PwmSlot<Self>;
}
pub trait Esp32I2cBackend: Esp32Backend { /* open, write, read, transfer, close */ }
pub trait Esp32AdcBackend: Esp32Backend { /* read_adc(pin) */ }
pub trait Esp32PwmBackend: Esp32Backend { /* write_pwm(pin, duty), release_pwm(pin) */ }
```

The slot traits are sealed with `Fits<B, Tag>`, `FEATURES` is computed from the
slots, and an absent feature refuses operations and releases as `Ok`. A backend
receives only a pin or bus already checked against the table. When BVM22 step
3.2 (held) splits `BoardHal`, the slot types go, as on the Uno R4.

### Line traits

`Esp32HwBackend<L>` owns one value for each, injected by the image:

| Trait | Operations |
| --- | --- |
| `GpioLines` | set the latch; enable the output; configure an input with a pull; read; disconnect |
| `I2cLine` | enable; write; read; write then read; disable; recover a stuck bus |
| `AdcLine` | start a conversion; poll for the result |
| `PwmLines` | attach a channel to a pin; set its duty; detach |
| `Clock` | microseconds since boot; wait |
| `Watchdog` | arm; feed |

Each is small enough for a fake to fail one call, or to change the pin and
then fail.

### Behaviour the middle floor fixes

* **GPIO.** Opening an output drives nothing. The first write sets the latch,
  then enables the output, so an active-low load never flashes on.
* **Release.** Input, no pull, output disabled, detached from any peripheral.
* **I²C.** Bus 0, SDA 21, SCL 22, 100 kHz. Every transfer has a bound (a named
  constant, 25 ms, provisional until BVM26's question 15). After a timeout the backend tries bus
  recovery and returns an error. The watchdog covers what the bound misses.
  BVM26 allows no I²C on a real board without this (BVM26, item BT).
* **ADC.** ADC1 only, 12 bits, widest attenuation, scaled to 16 bits as
  `(raw << 4) | (raw >> 8)`. The conversion poll is bounded. The converter is
  not linear near either rail, so no reference voltage is published for it and
  a driver must be given `reference_mv`.
* **PWM.** LEDC, 1 kHz, 16-bit duty; 65535 means fully on. Eight channels;
  opening a ninth pin is `ResourceBusy`, and a release frees its channel.
* **Errors.** `HalError` has four values. Every I²C failure maps to
  `UnsupportedMode`, as on the Uno R4, until BVM26 D6. One pure function does
  the mapping, shared with the virtual board. The exception is a stuck bus that
  recovery cannot free: `BoardFault`.

## HAL crate, licence and toolchain

* **`esp-hal` `=1.3.0`** (2026-12-08), MIT OR Apache-2.0. GPIO, UART and I²C
  master are stable. ADC and LEDC sit behind its `unstable` feature, and
  upstream says LEDC will change a lot, so the version is pinned exactly.
* Its minimum Rust is 1.100.0. The espup toolchain on the development machine
  (`bvm-esp`) is 1.100.0-nightly and ships `rust-src`, so
  `-Z build-std=core --target xtensa-esp32-none-elf` can build `core`, as the
  bench already does.
* Linker: `xtensa-esp32-elf-gcc`, and flashing: `esptool`. Both are on the
  machine, in the bench's ESP32 tool directory.
* **It does not build offline today.** No esp-hal crate is in the Cargo
  registry.
* Not used: `esp-println`, `esp-backtrace` (they would write to the protocol's
  UART), Wi-Fi, async executors.

### Downloads needed (none made)

Sizes are of the `.crate` files, read from crates.io's metadata.

| Crate | Version | Bytes |
| --- | --- | --- |
| `esp-hal` | 1.3.0 | 1,155,093 |
| `esp-metadata-generated` | 0.7.0 | 496,504 |
| `esp32` (register definitions) | 0.43.x | 486,067 |
| `esp-rom-sys` | 0.1.6 | 226,624 |
| `esp-bootloader-esp-idf` | 0.7.0 | 61,943 |
| `esp-config` | 0.9.0 | 33,811 |
| `esp-hal-procmacros` | 0.24.0 | 30,539 |
| `xtensa-lx-rt` | 0.24.0 | 30,108 |
| `esp-sync` | 0.4.0 | 13,055 |
| `xtensa-lx` | 0.13.0 | 5,545 |

About 2.5 MB. They also need third-party crates that are not in the registry
(at least `bitfield` 0.19, `delegate`, `document-features`, `embassy-futures`,
`embassy-sync` 0.8 and 0.9, `enumset`, `fugit` 0.5, `instability`,
`mutex-traits`, `static_cell`, `strum` 0.27, `proc-macro-crate`, and `jiff`
and `sha2` 0.11 for the bootloader support crate, with their dependencies).
**Their sizes were not measured**; a few megabytes is an estimate, not a
figure. The first step of E3 is `cargo generate-lockfile` (which downloads
index data), then a full list with sizes and licences for approval before
`cargo fetch`.

## Pin table, ESP32 DevKit V1

| GPIO | Modes | Notes |
| --- | --- | --- |
| 2 | output | on-board LED; a strapping pin, so no input or pull |
| 4, 13, 14, 16, 17, 18, 19, 23, 25, 26, 27 | input, output, pull-up, pull-down, PWM | 14 toggles briefly during boot |
| 21, 22 | the same, and I²C bus 0 (SDA, SCL) | one owner at a time |
| 32, 33 | the same, and ADC | ADC1 |
| 34, 35, 36, 39 | input, ADC | input only, no internal pulls, ADC1 |
| 0, 5, 12, 15 | none | strapping pins |
| 1, 3 | none | UART0, the protocol link |
| 6–11 | none | module flash |

* **ADC2 pins (0, 2, 4, 12–15, 25–27) offer no ADC.** ADC2 is unusable while
  Wi-Fi runs, and one table serves images with and without a radio.
* This is stricter than today's table, which gives the strapping pins every
  mode and marks ADC2 pins as ADC. Both `board-vm-esp32` and the host table in
  `board-vm-targets` change.
* An external pull-up on GPIO12 at reset stops the module booting. No software
  can prevent that; the README says so.

## P12: the pin-check agreement

1. `board-vm-esp32/tests/p12_pin_and_bus_checks.rs`, as the Uno R4's: every
   `u16` pin, bus and token, plus tokens above `u16::MAX`, against a recording
   backend. Allowed means exactly one backend call; otherwise the expected
   error and no call. The oracle reads only the public table.
2. `board-vm-targets`' table equals the crate's table, field by field.
3. The list of pins the image hands to the line traits lives in the middle
   crate, and a test requires it to equal the pins the table gives a mode.

## Fault injection

Two sets of fakes, both under the three assertions: the fault happened, it was
handled, and the board works again.

| Fake | What runs under it | Faults |
| --- | --- | --- |
| Recording line traits (E2) | the real `Esp32HwBackend` | every call failing; effect then failure; a release that fails; a conversion that never ends; a bus that stays stuck; no free channel |
| Line traits over F1's `FakeBus` (E6) | the real `Esp32HwBackend` | each `FaultKind` of a `FaultPlan`: address and data NACK, arbitration lost, stuck bus, clock stretch, unplug, power cycle |
| F2a's virtual board (E6) | `Esp32Board<B>` with all slots present | the same plans, through drivers and rules |

F1 and F2a are on `claude/bvm26-f2`, so E6 waits for them to merge.

## Transport

UART0 through the CP2102, 921600 8N1, as the bench uses. The stream implements
`DeviceByteStream` over the line.

* The boot ROM prints at 115200 before the program starts. The host must skip
  those bytes; a test feeds the server and client leading noise.
* A receive overrun drops the frame and resynchronises; a test injects one.
* A panic resets the chip and prints nothing. Reset leaves pins as inputs.
* The serve loop must give a background run further slices (issue #24182).
* A sleeping program feeds the watchdog from inside the wait.

## Flash and RAM budget

For comparison, the bench's live image (Arduino core plus the VM, measured
from an existing build): 346 KB of image, 64 KB of IRAM, 41 KB of static DRAM.
Without the Arduino core ours should be smaller.

| Resource | Budget | Board has |
| --- | --- | --- |
| Application image | 384 KiB | 4 MiB flash; 1 MiB application partition |
| Static DRAM (data and bss) | 64 KiB | 320 KiB usable |
| IRAM | 64 KiB | |
| Stack | at least 32 KiB | |

`build_image.sh` fails if a budget is exceeded or a section cannot be read.
The image uses the bench's layout: bootloader at `0x1000`, partition table at
`0x8000`, application at `0x10000`, made with `esptool elf2image` and the
bootloader and partition tool already on the machine.

## Tests

| Kind | What |
| --- | --- |
| Unit | each backend operation, its order of line calls, each refusal |
| Property (seeded) | any sequence of opens, writes, closes and fault stops leaves no pin driven and no channel held; ADC scaling is monotonic and reaches 0 and 65535 |
| Fuzz (seeded) | random and damaged bytes into the ESP32 server over fakes: no panic, and it still answers `HELLO` |
| Fault injection | the table above |
| P12 | above |
| Coverage | at least 95% of the two host crates |
| Hardware smoke | the owner's bench, never CI |

CI has no Xtensa toolchain. The image crate's `BUILD` checks what needs none
(formatting, exact version pins, licences in the lock file) and prints that the
image is **not built**. `build_image.sh` builds it and fails when anything is
missing. A green CI run is not evidence that the image builds.

Smoke run: flash; `HELLO`; drive pin 2 and read it on pin 4 through a jumper;
read the chip id register `0xD0` of a BME280 on bus 0; read it again with no
part and see an error; hold SDA low and see a bounded error, then recovery;
one ADC and one PWM reading. The result is recorded as a build check.

## Steps and "done when"

Each row is one pull request.

| Step | Contents | Done when | Needs |
| --- | --- | --- | --- |
| E1 | Backend traits and slots, `Esp32Board` I²C/ADC/PWM, new table, device descriptor, `board-vm-targets` | P12 and compile-fail tests pass; host tables agree | nothing |
| E2 | `Esp32HwBackend` and line traits, recording fakes | unit, property, fault and fuzz tests pass; 95% coverage | E1 |
| E3 | Image crate: GPIO, time, UART server, watchdog; `build_image.sh` | the image builds within budget and contains no print path to UART0; it declares `gpio` and `time` only | E2, download approval |
| E4 | I²C on esp-hal | builds; declares `i2c`; the bound and recovery are wired | E3 |
| E5 | ADC and PWM on esp-hal | builds; declares `adc` and `pwm` | E3 |
| E6 | F1 `FakeBus` line traits; virtual-board profile with every slot | each `FaultPlan` fault injected, handled, recovered | E2, BVM26 F2 merged |
| E7 | Smoke run | evidence from the owner's bench recorded | E4, E5, owner |
| P1–P6 | The Pico's E1, E2, E3, E4+E5, E6, E7 | the same | ESP32 E2 settled |

## The Pico, in brief

Same three floors: `board-vm-pico`, `board-vm-pico-firmware`, and a new
`board-vm-pico-rp2040` image crate.

* **HAL:** `rp2040-hal` 0.10.2 with `rp2040-boot2`, MIT OR Apache-2.0, as the
  bench uses. `thumbv6m-none-eabi` is installed. Seeded with the bench's lock
  file, dependency resolution succeeds offline, so **no download is expected**
  (nothing was compiled).
* **Transport:** USB CDC, as the bench: no adapter, and no pins spent.
* **Pins:** today's table. ADC on GP26–28. I²C bus 0 on GP4 (SDA) and GP5
  (SCL). The Pico W image keeps GP23, 24, 25 and 29 without a mode.
* **PWM:** eight slices of two channels. Pins 16 apart share a channel, so the
  second is `ResourceBusy`.
* **Budget:** 2 MB flash, 264 KB RAM; image 256 KiB, static RAM 64 KiB.

## Decisions

Given by the coordinator on 2026-12-29, **provisionally**, while the design
review of this spec was still running.

1. **Strapping pins.** 0, 5, 12 and 15 have no mode. GPIO2 stays, as output
   only, for the LED. It must be low or floating at boot; an output is driven
   only after boot, so the backend cannot break that. A circuit wired to GPIO2
   still can.
2. **Order.** E1 and E2 go now. BVM22 step 3.2 will rework the slot types;
   nothing is shipped, so that is accepted.
3. **I²C bound.** A named constant of 25 ms, provisional until BVM26's
   question 15 is answered. A stuck bus that recovery cannot free is
   `BoardFault`.
4. **Downloads**, when E3 starts: `cargo generate-lockfile` first, then the
   full list with sizes, then `cargo fetch` only if the total is under 50 MB
   and everything comes from crates.io; otherwise stop. The download itself
   still needs the owner's permission.
5. **CI never builds the Xtensa image.** Its `BUILD` says so, and
   `build_image.sh` fails closed.
6. **Pico transport** is USB CDC, as the bench (the bench Pico appears as
   `/dev/cu.usbmodem*`).
