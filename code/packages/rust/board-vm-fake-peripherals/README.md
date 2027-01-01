# board-vm-fake-peripherals

Fake sensors, buttons, LEDs and analog inputs, so that drivers and every Board
VM client language can be tested **without hardware**. `no_std`, no heap, no
host access. Spec: BVM24 ("Fakes first") and BVM26 §6.

## Where it sits

```text
board-vm-virtual (BVM26 F2)  ->  FakeBus  ->  parts + fault plans
```

It depends on nothing. An adapter for each board port's HAL lives with that
port; no firmware image links this crate.

## Parts

| Part | What it models |
| --- | --- |
| `Bme280` | chip id 0x60, reset values, calibration block, forced/normal/sleep modes, maximum measurement time, shadowed burst reads, register/data-pair writes, soft reset |
| `Lsm6dsox` | `WHO_AM_I` 0x6C, data rates, full scales, block data update (torn reads without it), auto-increment, data-ready bits, software reset |
| `ScriptedPart` | a register map with reset values, or an exact "expect / reply" script |
| `Button` | scripted or seeded presses, contact bounce, floats without a pull |
| `Led` | watches a pin: on, off, dimmed or undriven, with history |
| `AnalogSource` | constant, ramp, seeded noise, replay |

## Usage

```rust
use board_vm_fake_peripherals::*;

let clock = VirtualClock::new();
let mut bus = FakeBus::new(&clock, BusConfig::default());

// A warming room, and a sensor that NACKs the third read of its data.
let room = Environment {
    temperature_centi_c: Signal::ramp(2000, 3000, 60_000_000),
    ..Environment::default()
};
let faults = FaultPlan::new().with(FaultRule::once(
    Selector::Register(0xF7),
    2,
    FaultKind::AddressNack,
));
bus.attach(1, 0x76, Part::Bme280(Bme280::new(room)), faults)?;

bus.i2c_write(1, 0x76, &[0xF2, 0x01])?;
bus.i2c_write(1, 0x76, &[0xF4, 0x25])?; // forced measurement
clock.elapse_us(10_000);
let mut raw = [0; 8];
bus.i2c_write_read(1, 0x76, &[0xF7], &mut raw)?;
```

## Faults

A `FaultPlan` belongs to one part or pin. A rule picks transactions by
`Selector` (any, or a first register), starts at the `from`th match (counted
from 0) and lasts `Times(n)` or `Forever`. Transactions attempted while the
part is unplugged or the bus is stuck are not counted.

**A plan is checked when it is handed over.** `attach`, `connect` and
`set_pin_faults` refuse, with a typed `AttachError`, any fault the part or pin
cannot act out: a chip id on a scripted part, blank calibration on the
LSM6DSOX, a clock stretch on a pin, and so on. Passing that check does not
mean a rule will ever be reached, so assert that it was:

```rust,ignore
assert_eq!(bus.took_effect(1, 0x76, 0), 1); // rule 0 changed something once
```

`pin_took_effect` is the same for a pin. A NACK rule overtaken by a stuck bus
or a board reset on the same transaction counts zero. `NeverReady` counts only
when a status or data register is read while it is hiding a result: ask for a
measurement first.

Also refused: a rule that could not change anything (`Times(0)`, a clock
stretch of 0 us, a "wrong" chip id equal to the real one) as `EmptyRule`, and,
by panicking, an unplug window that ends no later than it starts. A script
keeps no state to lose, so it takes neither a timed power cycle nor an unplug.

#### A stuck part, or a passing hiccup

`NeverReady` lasts only for the transactions its rule covers. **A permanently
stuck part needs `Selector::Any` with `Count::Forever`** (`FaultRule::forever`
with `Selector::Any`). Any other selector or count models a transient fault:
the part recovers on the first transaction the rule does not cover. Two ways
this surprises:

* **LSM6DSOX:** a rule on a data register, with status polls in between, gives
  mostly live data. Each poll unsticks the part, and the next data read holds
  whatever is newest by then.
* **BME280:** a rule on the status register (0xF3) lets a driver that ignores
  the busy bit read a fresh conversion, because its data read is not covered.

`connect` never overwrites a pin's plan. With an empty plan it keeps the one
already there; with a non-empty one it returns `PinHasFaults`. Use
`set_pin_faults` to replace or clear.

### A part that goes away in the middle

An unplug or power blink inside a transaction looks the way it does to a real
controller, which only finds out when it waits for an acknowledge:

| Gone during | The board sees |
| --- | --- |
| an address byte (also the one after a repeated start) | `AddressNack` |
| a written byte | `DataNack` |
| a byte being read | **success**; that byte and the rest are 0xFF |

**So a driver must check its data. The bus will not tell it.** Re-read the
chip id after a suspicious sample, reject values the part cannot produce or
the world is unlikely to (BME280 compensation of all-ones raw words is not a
reading), and treat an all-0xFF burst as a missing part. A blink also resets
the part's configuration, which only a read-back shows.

A test sees what the board cannot with `i2c_events()` (which byte the part
left at) and `timed_took_effect(bus, address, TimedFault::Unplug)`.

A scheduled **board** reset inside a transaction is `BoardReset`, and every
failed transaction leaves its read buffer filled with 0xFF.

Parts are reached by type (`bme280_mut`, `registers_mut` and so on), so one
cannot be swapped for a kind its fault plan was not checked against.

A stuck bus returns `BusError::NoResponse`. That is not a timeout: a virtual
board must send **no reply**, as a board without a bus timeout would.

## Known answers and their sources

| What | Source |
| --- | --- |
| BME280 temperature and pressure compensation: UT 519888, UP 415148 give t_fine 128422, 25.08 °C, 100653 Pa | Bosch BMP280 data sheet BST-BMP280-DS001-26 rev 1.26, section 3.12 (same formulas). The figure swaps the UT/UP register addresses |
| BME280 registers, reset states, write protocol, timing | BST-BME280-DS001-23 rev 1.23 |
| LSM6DSOX registers, defaults, sensitivities, data rates | ST DS12814 rev 4 |

**No known answer for humidity:** the BME280 data sheet has no worked example.
Humidity is checked by decoding the fake's integer-inverted raw values with
the data sheet's floating-point formula, which catches a transcription error
in either but not an error in the data sheet. The `h1`–`h6` calibration values
are invented for the fake. No value here has been compared with hardware yet
(BVM26 H1).

## Testing

```bash
cargo test -p board-vm-fake-peripherals
cargo llvm-cov -p board-vm-fake-peripherals --summary-only
```

`proptest` is not in the workspace lock file, so the property tests draw their
cases from the crate's own seeded `noise` function.

The [BMP388 forced-mode fixture](../../../fixtures/board-vm/devices/BMP388.md) supports a clocked pressure and temperature conversion on the same fake bus.
