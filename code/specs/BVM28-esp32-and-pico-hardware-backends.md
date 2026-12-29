# BVM28 — Hardware backends for the ESP32 DevKit V1 and the Raspberry Pi Pico

Issue [#24249](https://github.com/adhithyan15/coding-adventures/issues/24249),
part of #24180. It does the work that BVM26 calls PT1 (Pico) and PT2 (ESP32),
plus the GPIO and protocol image both boards still lack. BVM26 is on branch
`claude/bvm26-f2` and is not merged. The ESP32 comes first, then the Pico.

**Status: plan, revision 2.** The design review of revision 1 found it not
sound (three major findings: the UART receive path, the I²C bound and recovery,
and duplicated backends). **Step E1 is built**; nothing drives a chip.

## The problem

`board-vm-esp32` and `board-vm-pico` each define a backend trait, a pin table
and a HAL that checks every pin against that table. No code implements either
trait on a chip, so no image exists and nothing drives a pin.

## Crate layout

Three floors, and one implementation of the middle logic for both boards.

```text
 board-vm-esp32 / board-vm-pico   pin table, board policy, backend traits, BoardHal
        |
 board-vm-line-backend (new)      line traits, LineBackend<L, P, ..>, RxRing: every
        |                         decision, host-tested over fake lines
 board-vm-<board>-devkit image    the line traits over esp-hal / rp2040-hal,
        (new; own workspace)      interrupt stubs, the entry point
```

| Crate | Holds | Built and tested |
| --- | --- | --- |
| `board-vm-line-backend` | The line traits; **one** generic backend; the receive ring | host, main workspace |
| `board-vm-esp32`, `board-vm-pico` | The pin table; the `BoardPolicy`; the backend traits and their implementation for `LineBackend`; `BoardHal` | host, main workspace |
| `board-vm-esp32-firmware`, `board-vm-pico-firmware` | The protocol server over a stream that reads the ring | host, main workspace |
| `board-vm-esp32-devkit-v1`, `board-vm-pico-rp2040` | Register access only | by hand, on a machine with the toolchain |

An image crate has its own `[workspace]` and `Cargo.lock`, so a chip HAL never
enters the main lock file. It must hold no decision: a branch there is untested
code, so it belongs a floor down.

### One backend and a policy

```rust
pub struct LineBackend<L, P, I2c, Adc, Pwm> { .. }   // the markers are the board crate's

pub trait BoardPolicy {
    // pin table, bus pins, ADC width, PWM channel count, and the rule for
    // which pins share a channel
}
```

The ESP32 backend is `LineBackend<L, DevKitV1, ..>` and the Pico's is
`LineBackend<L, PicoPolicy, ..>`. `board-vm-esp32` implements `Esp32Backend` for
it, and `board-vm-pico` implements `PicoBackend`. The virtual esp32 profile
later runs the same backend over fake lines.

### How one type gives a different feature set per step

The last three type parameters are the slot markers, `Present` or `Absent`,
and **the image writes them**. `Esp32Backend`'s associated slot types are those
parameters; `Esp32I2cBackend` is implemented only where `L: I2cLine`. So
`Present` over lines without I²C does not compile, E3's image is
`LineBackend<EspLines, DevKitV1, Absent, Absent, Absent>`, and a later step
changes one argument. The
**released** image's type is an alias in `board-vm-esp32`,
`DevKitV1Released<L>`; the image crate uses that alias and no other, and a host
test compares its `FEATURES` with what `board-vm-targets` says of the board. A
step that releases a feature changes the alias, and the test makes it change the
table too.

### Backend traits

The pattern is the Uno R4's (BVM22a): `Esp32Backend` with `type I2c`, `type
Adc`, `type Pwm`, no default; one trait per feature, no default methods; sealed
slot traits; `FEATURES` computed from the slots; an absent feature refuses
operations and releases as `Ok`. A backend receives only a pin or bus already
checked against the table. BVM22 step 3.2 (held) will rework the slots.

### Line traits

| Trait | Operations |
| --- | --- |
| `GpioLines` | set the latch; enable the output; configure an input with a pull; read; disconnect |
| `I2cLine` | enable (open-drain only); write, read and write-then-read, each given its deadline; disable |
| `I2cPins` | detach the peripheral; drive SCL low or release it (open-drain); read SDA; read SCL; re-attach |
| `AdcLine` | start a conversion; poll for the result |
| `PwmLines` | set a channel's duty; attach it to a pin; detach. **No frequency** |
| `Clock` | microseconds since boot; a short pause |
| `CallGuard` | arm for so many milliseconds; disarm |
| `Watchdog` | feed (the image arms it at boot) |
| `LinkPoll` | give the host link its turn; cannot fail (nothing to do on an interrupt-fed UART) |

Each is small enough for a fake to fail one call, or to take effect and then
fail.

### Behaviour the middle floor fixes

* **GPIO.** Opening an output drives nothing. The first write sets the latch,
  then enables the output, so an active-low load never flashes on.
* **Release.** Input, no pull, output disabled, detached from any peripheral.
  A release never fails because a bus is stuck (a release that can never
  succeed locks a fail-closed board; see the lesson of that name).
* **ADC.** ADC1 only, 12 bits, widest attenuation, scaled to 16 bits as
  `(raw << 4) | (raw >> 8)`. The conversion poll is bounded. The converter is
  not linear near either rail, so no reference voltage is published and a
  driver must be given `reference_mv`.
* **PWM.** The duty is set **before** the channel is attached. 65535 means
  fully on, which the middle floor maps to the hardware's 65536. The image
  chooses the frequency (1 kHz proposed); it is not part of the trait, and
  whether a servo gets its own call is BVM26's open question 3. Eight
  channels; a ninth pin is `ResourceBusy`, and a release frees its channel.
  Risk: esp-hal's LEDC channel borrows its timer, so the image may need the
  timer in a `'static` cell, and upstream says the LEDC API will change
  (both to be confirmed against the source).

### I²C: the bound

Bus 0, SDA 21, SCL 22, 100 kHz.

| Constant | Value | Meaning |
| --- | --- | --- |
| `I2C_MAX_TRANSFER_BYTES` | 32 each way | what a `bytes` value holds; a longer request is refused with nothing touched |
| `I2C_BOUND_MS` | 25, **provisional** (BVM26 question 15) | the *expected* bound of one transfer, evidenced at E7 |
| `ESP32_IMAGE_WATCHDOG_MS` | 30,000, **provisional** | the *guaranteed* bound; its outcome is `board_reset`, not an error |

At 100 kHz the longest transfer (two address bytes and 64 data bytes, nine
clocks each) takes about 6 ms, so 25 ms has a fourfold margin.

The review asked for a non-blocking `I2cLine` (start, then poll) so that the
middle floor owns the deadline. **esp-hal 1.3.0 offers none**: its stable
transfers are blocking `write`, `read` and `write_read`, and the other form is
a future, whose drop blocks until the bus is released. So in V1:

* the middle floor computes the deadline and passes it down, and the image
  applies it with `Config::with_software_timeout(SoftwareTimeout::Transaction(..))`
  (stable), with the hardware SCL timeout `Config::with_timeout(BusTimeout)`
  (`unstable`) as well;
* whether the software timeout covers every wait inside the driver, including
  its own cleanup after an error, is **not verified**. The image watchdog
  (below) is what bounds that;
* the original ESP32's I²C FIFO may not take 32 bytes plus the address in one
  command. **Not verified**; E4 reads the source and tests it. If it does not
  fit, the board policy caps writes at 31.

### I²C: recovery

The loop is in the middle floor, over the `I2cPins` primitives:

1. detach the peripheral and release both lines;
2. if SCL reads low after release, the bus is unrecoverable: stop at once;
3. otherwise clock SCL nine times with SDA released, open-drain only, then
   make a STOP, and if SDA is still low make it once more. All nine whatever
   SDA reads: a target cut off while sending shows a 1 bit as a free line;
4. re-attach and re-initialise the peripheral.

**A per-call guard (E4).** A second hardware timer, which the middle floor
arms around each I²C transfer and disarms after it, bounds a hung line call in
tens of milliseconds: `I2C_GUARD_MS`, 50, provisional. Its expiry is also a
reset. The middle floor and its fakes get the `CallGuard` trait in E2; E4
implements it over a timer.

The whole of it is bounded by `I2C_RECOVERY_BOUND_MS` (5 ms proposed). It is
tried again on the next transfer: nothing latches.

**Errors.** An ordinary I²C failure (NACK, arbitration, a timeout that
recovery clears) is `UnsupportedMode`, as on the Uno R4 until BVM26 D6. A bus
that recovery cannot free is proposed as `BoardFault`; that changes the
mapping every board shares, so it is an owner question (below), and the tests
require that it does not latch: once the line is freed, the next transfer
succeeds. `close` succeeds even on a stuck bus. One pure function does the
mapping, shared with the virtual board.

## Transport

UART0 through the CP2102, 921600 8N1, as the bench uses.

**Receive is interrupt driven.** The ESP32's receive FIFO is 128 bytes, about
1.4 ms at this rate, a frame can be 1,024 bytes, and the CP2102 offers no
usable RTS/CTS. Polling would overrun during an I²C transfer, a conversion, a
sleep or a background slice. So:

* `RxRing` (in the shared crate) is a single-producer, single-consumer ring of
  4,096 bytes (BVM27's `rx_buffer_bytes` for the ESP32), with a compile-time
  assertion that it holds a whole wire frame;
* the image's interrupt handler does one thing: push each byte. It runs from
  RAM and takes no lock;
* it uses **atomic loads and stores only, no compare-and-swap**, so it works
  on the Pico's `thumbv6m` as well;
* the interrupt **pushes the bytes it already holds before it reports a
  loss**, so that the mark falls at the hole; the reader reads the loss
  count, the ring's head and the loss count again, and uses the head only when
  the two counts agree;
* a full ring or a hardware overrun sets a sticky flag; the reader drops the
  frame in progress, resynchronises and reports it;
* fakes test wrap-around, overflow, overrun and a push between every pair of
  reads.

The UART interrupt calls (`set_interrupt_handler`, `listen`) are `unstable`
in 1.3.0; `RxConfig::with_fifo_full_threshold` and `with_timeout` are not.

**The Pico** is USB CDC. The USB interrupt polls the stack and pushes into the
same ring. Wherever an interrupt cannot be used, USB is polled inside every
wait (sleep, I²C, conversion, between slices), at intervals of 1 ms at most.
USB holds the host back when the board is not reading, so bytes are not lost.

**Resets.**

* The host opens the port with **DTR and RTS held deasserted**, because the
  DevKit's auto-reset circuit uses them. The virtual profile mirrors this:
  opening a session does not reset it; a reset is an injected event that leaves
  every pin undriven, changes the boot nonce and emits ROM text.
* The boot ROM prints at 115200. The host skips those bytes, at the start **and
  in the middle of a session** (a test injects both).
* A panic and a watchdog expiry cause a **system** reset, never a CPU-only one
  (`RwdtStageAction::ResetSystem`; `system::software_reset` for a panic, whose
  scope E7 verifies).
* A panic prints nothing.
* **Boot nonce:** one hardware RNG read mixed with the cycle counter, per boot.
  Without the radio the RNG is not a true random source, so the claim is only
  that boots differ; E7 checks ten reboots give ten nonces.

**The image watchdog** is the RTC watchdog (RWDT), in `rtc_cntl`
(`unstable`). BVM27 4.5 requires `image_watchdog_ms >= 2 * POLL_BOUND_MS`; the
ESP32's provisional figures give `POLL_BOUND_MS` = 900 + 250 = 1,150 ms.
`ESP32_IMAGE_WATCHDOG_MS` is 30,000, **provisional**: until BVM27 W7 makes
every run a bounded `poll`, one foreground run can compute for about 20 s. It
is fed from every wait and between serve calls, and a compile-time assertion
holds the inequality. W7 then lowers it. Because the image owns this timer, it
does not advertise BVM22 bit 13 (`watchdog`).

The 30 s figure stands only on these conditions:

* it is the BT bound of this port until the per-call guard exists;
* **no `power` load qualifies on this port while it stands**;
* every loop that feeds it has its own tested bound, so a stuck clock or a
  condition that never comes cannot keep the board fed for ever.

## HAL crate, licence and toolchain

* **`esp-hal` `=1.3.0`** (2026-12-08), MIT OR Apache-2.0, pinned exactly.
* Checked against the published 1.3.0 API pages:

| Needed | Stability |
| --- | --- |
| `gpio` `Output`, `Input`, `OutputConfig` (`with_drive_mode`, `with_pull`) | stable |
| `gpio::Flex` (needed for detach and re-attach) | `unstable` |
| `uart` read and write; `RxConfig` FIFO threshold and timeout | stable |
| UART interrupts (`set_interrupt_handler`, `listen`) | `unstable` |
| I²C master blocking transfers; `SoftwareTimeout` | stable |
| I²C `BusTimeout`, `force_scl_low` | `unstable` |
| `analog` (ADC), `ledc`, `rtc_cntl` (RWDT), `timer`, `delay` | `unstable` |

  So **E3 already needs `unstable`** (the receive interrupt and the watchdog).
  Not checked (the documentation host refused further requests, or the page
  did not say): the `DriveMode` variants, the LEDC lifetimes, RNG details.
* Minimum Rust 1.100.0. The `bvm-esp` espup toolchain on this machine is
  1.100.0-nightly with `rust-src`, so `-Z build-std=core` can build `core`, as
  the bench does. Linker `xtensa-esp32-elf-gcc` and `esptool` are in the
  bench's tool directory.
* **It does not build offline today.** No esp-hal crate is in the registry.
* Not used: `esp-println`, `esp-backtrace` (they write to the protocol's
  UART), Wi-Fi, async executors.

## Pin table, ESP32 DevKit V1

| GPIO | Modes | Notes |
| --- | --- | --- |
| 2 | output, PWM | on-board LED; a strapping pin |
| 4, 13, 14, 16, 17, 18, 19, 23, 25, 26, 27 | input, output, pull-up, pull-down, PWM | |
| 21, 22 | the same, and I²C bus 0 (SDA, SCL) | one owner at a time |
| 32, 33 | the same, and ADC | ADC1 |
| 34, 35 | input, ADC | no output, **both pull modes refused** |
| 36, 39 | ADC | no digital input: the SAR ADC glitches them (chip erratum) |
| 0, 5, 12, 15 | none | strapping pins |
| 1, 3 | none | UART0, the protocol link |
| 6-11 | none | module flash |

* GPIO2 must be low or floating at boot. An output is driven only after boot.
* GPIO14 emits a signal during boot, so it is **unfit for a `power` load**.
* ADC2 pins offer no ADC: ADC2 is unusable while Wi-Fi runs, and one table
  serves images with and without a radio.
* `latch_before_direction` (BVM26) is set for a port only on oscilloscope or
  logic-analyser evidence.
* An external pull-up on GPIO12 at reset stops the module booting; no software
  prevents that.

## P12: the pin-check agreement

1. `board-vm-esp32/tests/p12_pin_checks.rs`: every `u16` pin, bus and token,
   plus tokens above `u16::MAX`, against a recording backend. Allowed means
   exactly one backend call; otherwise the expected error and no call. The
   oracle reads only the public table.
2. `board-vm-targets`' pin table equals the crate's table, field by field. It
   shows no I²C bus for the board until E8.
3. An image hands the line traits only pins the policy's table gives a mode,
   and a host test of the policy requires that.

## Fault injection

Every fake shows three things: the fault happened, it was handled, and the
board works again.

| Fake | What runs under it | Faults |
| --- | --- | --- |
| Recording line traits (E2) | the real `LineBackend`, with each board's policy | every call failing; effect then failure; a release that fails; a conversion that never ends; SDA stuck, SCL stuck, freed later; no free channel; ring overflow |
| Line traits over F1's `FakeBus` (E6) | the same | each `FaultKind` of a `FaultPlan` |
| F2a's virtual board (E6) | `Esp32Board<LineBackend<..>>` | the same plans, through drivers and rules |

F1 and F2a are on `claude/bvm26-f2`, not merged, so E6 waits. A fake must
model the real limits, not agree with everything, so E7 checks each fake's
assumption about a line once on hardware.

## Flash and RAM budget

For comparison, the bench's live image (Arduino core and the VM, measured from
an existing build): 346 KB of image, 64 KB of IRAM, 41 KB of static DRAM.

| Resource | Room | Budget |
| --- | --- | --- |
| Application image | 1 MiB partition of 4 MiB flash | set from E3's first measurement plus a margin, then ratcheted down only |
| Static DRAM | the real DRAM segment, about 176 KiB | the same way |
| IRAM | | the same way |
| Stack | what the segment leaves | at least 32 KiB, **computed from the linker's stack symbols**, not assumed |

`build_image.sh` fails if a budget is exceeded or a symbol or section cannot be
read. The image uses the bench's layout (bootloader at `0x1000`, partition
table at `0x8000`, application at `0x10000`), made with `esptool elf2image` and
the bootloader already on the machine. The bootloader's SHA-256 and licence
(ESP-IDF's, Apache-2.0, as shipped in the Arduino core) are recorded with the
image.

## Tests

| Kind | What |
| --- | --- |
| Unit | each backend operation, its order of line calls, each refusal |
| Property (seeded) | any sequence of opens, writes, closes and fault stops leaves no pin driven and no channel held; ADC scaling is monotonic and reaches 0 and 65535; any interleaving of ring pushes and reads keeps byte order |
| Fuzz (seeded) | random and damaged bytes into the server over fakes: no panic, and it still answers `HELLO` |
| Fault injection | the table above |
| P12 | above |
| Coverage | at least 95% of the host crates |
| Hardware | the owner's bench, never CI |

### Checks that fail closed

* **CI has no Xtensa toolchain and never builds the image.** The image crate's
  `BUILD` says so. It runs what needs none: formatting, exact version pins,
  licences, **no `esp-println` or `esp-backtrace` in the lock file**, and a
  **count of branch keywords** (`if`, `match`, `while`, `for`, `loop`) in the
  image's sources that may only go down.
* `build_image.sh` fails when anything is missing, and checks the ELF's symbols
  for print and backtrace code.
* The image's check asserts that the **`fakes` feature is off**. A lock file
  does not record features, so it reads the manifest and the output of
  `cargo tree -e features`.
* The image evidence records a **hash of the source tree** it was built from,
  and reads as stale when the tree changes.

A green CI run is not evidence that the image builds.

## Steps and "done when"

Each row is one pull request.

| Step | Contents | Done when | Needs |
| --- | --- | --- | --- |
| E1 | Backend traits and slots, `Esp32Board` I²C/ADC/PWM, new table, device descriptor, host pin table | P12 and compile-fail tests pass; host table agrees; `board-vm-targets` shows **no** I²C | nothing |
| E2 | `board-vm-line-backend`: line traits, `LineBackend`, recovery, `RxRing`, the DevKit policy, recording fakes | unit, property, fault and fuzz tests pass; 95% coverage | E1 |
| E3a | Image crate manifest and lock file | the full dependency list with sizes, licences and checksums is shown and approved; a check asserts that `board-vm-line-backend`'s `fakes` feature is off in the image | owner approval |
| E3b | Image: GPIO, time, UART with the receive interrupt, watchdog; `build_image.sh` | builds; declares `gpio` and `time` only; budgets set from the measurement; no print path | E2, E3a |
| E4 | I²C on esp-hal | builds; a **qualification** build declares `i2c`; the released image does not; its `I2cPins` only ever releases a line or pulls it low (open-drain), which the middle floor relies on and cannot check | E3b |
| E5 | ADC and PWM on esp-hal | builds; declares `adc` and `pwm`; the capability report fits | E3b |
| E6 | `FakeBus` line traits; virtual-board profile with every slot | each fault injected, handled, recovered | E2, BVM26 F2 merged |
| E7 | Hardware qualification, **this board's BT gate** | the evidence below | E4, E5, owner |
| E8 | Release I²C | the released image declares `i2c` and `board-vm-targets` shows it | E7; BVM22 3.4, or a capability report that fits |

**E7, on the owner's bench.** A host script opens and releases **every pin in
every mode** the table offers. Each fake's assumption about a line is checked
once. A driven pin goes undriven after each of: panic, watchdog expiry, the EN
button, and opening the port. SDA held low and SCL held low each give a bounded
error and recovery once freed, and so does SCL pulled low in the middle of a
transfer. After a NACK (no part answers), both lines read high and the next transfer to
a present part succeeds. A chip id is read from a BME280, and an error
with no part. One ADC and one PWM reading. The result is a build check, not a
publication.

### As built: E1

* The slots are on `Esp32Backend` in `board-vm-esp32`. `LineBackend` and its
  type parameters arrive with E2.
* The HAL refuses a transfer above 32 bytes in either direction with
  `UnsupportedMode`, before the backend hears of it.
* A pin with only ADC (36, 39) counts as usable: the fault stop releases it.
* The compile-fail tests' error codes are checked with a nightly `cargo test
  --doc`; stable rustdoc only checks that they fail.
* The receive ring, recovery, deadlines and policies are E2.

### As built: E2

* The backend's operations are inherent methods of `LineBackend`, and
  `board-vm-esp32` writes `Esp32Backend` and the feature traits once for each
  of the eight combinations of markers. Generic implementations are circular (a
  `Present` slot needs the feature trait, whose supertrait needs the slot) and
  do not compile. So the markers have no defaults.
* A pin a PWM channel holds refuses `configure_gpio` with `ResourceBusy`, and a
  GPIO release leaves it to `release_pwm`, so a refused open changes nothing.
  The runtime already gives a pin one owner.
* Two bounds the plan did not name: the conversion poll is 1 ms
  (`ADC_BOUND_US`), and every loop that waits is bounded by a count as well as
  by the clock, so a stopped clock ends it.
* A recovery gives the pins back to the peripheral even when it fails, so a
  line freed later needs nothing more. A NACK runs no recovery.
* After a lost byte the ring discards what it holds, skips to the next
  delimiter and delivers it, so the server rejects the broken frame.
* The DevKit's longest write is 32 until E4 has read the FIFO's size.
* The `fakes` feature holds the recording lines. The ring as a
  `DeviceByteStream` over a real UART is E3b's.

## The Pico, in brief

The same floors and the **same `LineBackend`**: the Pico's step is a policy, an
image and their tests (P1 the policy and table, P2 the policy's tests, P3 the
image, P4 I²C, ADC and PWM, P5 the bench).

* **HAL:** `rp2040-hal` 0.10.2 with `rp2040-boot2`, MIT OR Apache-2.0, as the
  bench. `thumbv6m-none-eabi` is installed. Seeded with the bench's lock file,
  dependency resolution succeeds offline, so no download is expected (nothing
  was compiled).
* **Transport:** USB CDC, as the bench (`/dev/cu.usbmodem*`).
* **Pins:** today's table. ADC on GP26-28. I²C bus 0 on GP4 and GP5. The Pico W
  image keeps GP23, 24, 25 and 29 without a mode.
* **PWM:** eight slices of two channels; pins 16 apart share a channel, so the
  second is `ResourceBusy`.
* **Budget:** 2 MB flash, 264 KB RAM, set the same way.

### As built: the Pico's host step (P1 and P2)

* `board-vm-pico` has `PicoPolicy`, `PicoReleased` (GPIO and time),
  `PicoRxRing` (4,096 bytes, BVM27) and its own literal pin-table test.
* PWM channel `n % 16` is the slice wiring: slice `(n / 2) % 8`, channel
  `n % 2`.
* USB polling is the `LinkPoll` line trait. The backend calls it from the
  sleep, the conversion poll, the recovery clocks and either side of a
  transfer, so those waits leave no gap over 1 ms. **A blocking I²C transfer
  cannot be polled** (about 6 ms for the longest, up to the bound when a
  target stretches the clock), so P3's image still needs the USB interrupt.
  "Between slices" is the image's serve loop, P3.
* The policy covers I²C, ADC and PWM, and tests drive them through
  `LineBackend`, but `PicoBackend` has no feature slots and `PicoBoard` offers
  GPIO and time only. **No step above gives the Pico the contract E1 gave the
  ESP32.** It needs its own step before P4. That step also decides whether the
  per-combination backend macro moves to `board-vm-line-backend`: it names the
  board's own traits, and the Pico has no feature traits yet to name.

## The capability report does not fit

Found while building E1: with I²C, ADC and PWM together, the ESP32's
`CAPS_REPORT` is longer than one 256-byte frame (about 269 bytes by count), and
the board answers with an error. Any two of the three fit, and tests hold the
combinations the plan relies on: GPIO and time (E3b), with I²C (E4's
qualification build), and with ADC and PWM (E5's released image).

It blocks **E8**, not E5: only a released image with all three is affected. E8
needs BVM22 step 3.4, which removes `CAPS_QUERY` (issue #24245), or a report
that fits. The ESP32's frame size is not raised.

## Decisions

Given by the coordinator on 2026-12-29, **provisionally**.

1. Strapping pins 0, 5, 12 and 15 have no mode; GPIO2 is output (and PWM) only.
2. E1 and E2 go now; BVM22 3.2 may rework the slot types.
3. The I²C bound is a named constant of 25 ms, provisional.
4. CI never builds the Xtensa image; the build script fails closed.
5. The Pico's transport is USB CDC.

## Owner questions

1. **Downloads for the ESP32 image (needed for E3a).** Nothing is to be
   downloaded, **not even the crate index**, until you say so. Building these
   crates **runs third-party build scripts and procedural macros on your
   machine**. The Espressif crates, all `MIT OR Apache-2.0`, as crates.io's
   metadata reports them (read through a summarising fetch; the lock file is
   the authority on checksums):

   | Crate | Bytes | SHA-256 |
   | --- | --- | --- |
   | `esp-hal` 1.3.0 | 1,155,093 | `e4674fd3b84d1c4bc941ce78d18961aca1121f80de7b339de87929b40541f88f` |
   | `esp-metadata-generated` 0.7.0 | 496,504 | `a2f9af13bb77c04aff7e7baea05f315a4175187b39c4f501531bad0f9b251c70` |
   | `esp32` 0.43.0 | 486,067 | `72ddbdc27ce06bcd2898e3cd34d71bebe18aef6684f77cf72dd8cba222ed31b8` |
   | `esp-rom-sys` 0.1.6 | 226,624 | `42cdf84a2235074b9a03b9effd92d86f71cd6585991d96694f6f2b6f937a6d0b` |
   | `esp-bootloader-esp-idf` 0.7.0 | 61,943 | `5ab29fbac6e381319df12f943869c98846be35face209e3cbac2cc1aa7333ab2` |
   | `esp-config` 0.9.0 | 33,811 | `148808e2a80179f9e5b27415e550305bbeb587ece926fa3c30222c8cae94625c` |
   | `esp-hal-procmacros` 0.24.0 | 30,539 | `6713bc004d57f9bf3151b5ec39d0cd2388c3d5ef5432629dcdc5432dbe46f607` |
   | `xtensa-lx-rt` 0.24.0 | 30,108 | `1c85ae5fa56df057df6a4a4dd79bf87a8f72a306b1f606ee88f4a54506a19edc` |
   | `esp-sync` 0.4.0 | 13,055 | `f0ad3b5b0bddac18f240d78f25fcbafd0b44c4d1f6130a734e281fc69439663d` |
   | `xtensa-lx` 0.13.0 | 5,545 | `e012d667b0aa6d2592ace8ef145a98bff3e76cca7a644f4181ecd7a916ed289b` |

   There are also third-party crates not in the registry (at least `bitfield`
   0.19, `delegate`, `document-features`, `embassy-futures`, `embassy-sync`,
   `enumset`, `fugit` 0.5, `instability`, `mutex-traits`, `static_cell`,
   `strum` 0.27, `proc-macro-crate`, `jiff`, `sha2` 0.11 and their
   dependencies). Their versions, sizes, licences and checksums are not known
   until the index is read. The proposal: allow the index
   (`cargo generate-lockfile`), see the full list, then allow the fetch if it
   is under 50 MB and all from crates.io.
2. **A bus that recovery cannot free: `BoardFault`?** Proposed yes, without
   latching. It is a cross-board rule, so it belongs in BVM26: under item BT
   ("on a stuck bus that recovery cannot free, the call is a board fault, the
   next transfer tries recovery again, and closing the bus still succeeds") and
   question 15. BVM26 is not on this branch, so it is recorded here.
3. **The BOOT button (GPIO0) as an input?** Proposed: **no** for V1. It is a
   strapping pin.
