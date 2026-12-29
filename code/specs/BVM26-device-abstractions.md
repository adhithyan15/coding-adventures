# BVM26 — Device abstractions: sensors, drivers and composed systems

**Status:** proposed design, 2026-12-28. Docs only; nothing here is
implemented. The owner asked for the feature (issue #24180); the choices
below are proposals, and [Open questions](#open-questions-for-the-owner)
lists the ones only the owner can make.
**Extends:** [BVM18](BVM18-board-profiles-and-peripheral-drivers.md) (profiles
and drivers), [BVM04](BVM04-board-vm-host-sdks.md) (host SDKs), BVM04g
(Elixir), BVM04h (session protocol).
**Depends on:** [BVM22](BVM22-static-capability-tables.md) (feature bits, on
branch `claude/board-vm-static-capabilities`) and
[BVM24](BVM24-bus-sensor-and-interrupt-workloads.md) (fake peripherals and VM
additions D1–D9, on branch `claude/board-vm-sensor-workloads`; **D1–D9 are not
approved**). The BVM22 and BVM24 links resolve once those branches merge.

## The idea

A person should be able to say "give me the temperature" or "light the LED
when it is too hot", in Python, Ruby, Elixir, Lua or AWK, without writing I²C
register reads or compensation arithmetic.

Think of four floors in a building. Each floor talks only to the one below:

```text
 4  composition   filter, threshold, pipeline, several devices   (your language)
 3  device        a typed object: temperature in °C, g, pressed  (your language)
 2  driver        one part's register map and arithmetic         (Rust, once)
 1  bus           I²C / SPI / ADC / PWM / GPIO operations        (Board VM calls)
```

Floors 1 and 2 are written once, in Rust. Floors 3 and 4 are written in each
language, so that they feel native there. This is the rule the clients already
follow: their READMEs say that framing, bytecode and validation live in Rust
and the language is sugar over it.

## What exists today

Checked in the code at this branch's base (`817a99482d`). "In code" is not a
claim that a board has been qualified with the part; this spec did not check
hardware evidence.

| Calls | IR and runtime | Real board HAL | Fake board | Session `asm` words | `native_c` eject |
| --- | --- | --- | --- | --- | --- |
| `gpio.open/write/read/close` | yes | ESP32, Pico, Uno R4 | loopback, Elixir `SimHal` | yes | yes |
| `time.sleep_ms/now_ms` | yes | ESP32, Pico, Uno R4 | loopback, Elixir `SimHal` | yes | yes |
| `pwm.write` (duty only) | yes | Uno R4 only | none | yes | no |
| `adc.read` (scaled to 16 bits) | yes | Uno R4 only | none | yes | no |
| `dac.write_u12` | yes | Uno R4 only | none | yes | no |
| `i2c.open/write_u8/read_u8/write/read/transfer` | yes | Uno R4 only | none | `write` and `transfer` named, but no word pushes bytes | no |
| `spi.open/transfer` | yes | Uno R4 only (1 MHz, mode 0, fixed) | none | named; no word pushes bytes | no |
| `uart`, `can`, `rtc`, `watchdog`, `storage`, network, `led_matrix` | yes | Uno R4 only | none | named | no |

Declared or missing, not end to end:

- `program.emit_event` (`0x70`) and `program.log_u16` (`0x71`) are listed by
  BVM02 and have no code.
- Pin interrupts have a reserved feature bit and no call.
- There is no `i2c.close` or `spi.close` call, no instruction that reads a byte
  out of a `bytes` value, no division, no arithmetic shift, no way to narrow a
  computed `u32` to the `u16` that `pwm.write` takes, and no call that sets the
  PWM frequency.
- A run report carries **one** value, and only when the program halts. A
  `bytes` value holds at most 32 bytes.
- Every I²C failure on the Uno R4 is `HalError::UnsupportedMode`. A missing
  sensor reaches the host as error `0x0200` "runtime rejected program", with
  the bytecode offset of the failing call. No timeout is configured on `Wire`.
- The fakes: `board-vm-loopback` (behind `sim://`) runs GPIO and time and
  returns no values. A second `SimHal` lives inside the Elixir NIF crate.
  Ruby and Python tests script replies by hand (`fake_board.rb`,
  `pty_board.py`). None has an I²C bus.
- The board nonce is a constant in each firmware, so a host cannot tell from
  `HELLO` that a board has reset.

**So the sensor drivers in this spec work on real hardware only on the Uno R4
WiFi today.** GPIO devices (button, LED) work on all three boards. I²C, ADC and
PWM on the ESP32 and Pico are port work, not part of this spec.

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | Where drivers live | One Rust crate, `board-vm-drivers`. Languages get device objects and composition; they do not copy register maps or compensation arithmetic |
| 2 | How a driver talks to a board | Sans-I/O: the driver returns the next bus operation as a BVM1 module and is handed the run report. Each client's existing transport carries it |
| 3 | User-written drivers | Each language exposes the bus layer, so a user can write a driver for another part in their own language |
| 4 | Where conversion runs | On the host in V1. Nothing in V1 needs an unapproved VM addition |
| 5 | What runs on the board | Only a **rule** the user deploys explicitly. No call moves work to the board or back on its own |
| 6 | Capabilities | A device is checked against an injected board profile when constructed, before any upload |
| 7 | Fakes | One Rust model of the parts and one virtual board running the firmware's own dispatcher and interpreter; every language tests against it |
| 8 | Errors | One taxonomy in every language; a cause the board cannot report is `unknown`, never guessed |
| 9 | Ejection | Host pipelines never eject. Rules eject when `native_c` admits every call they use |

## 1. Layers

### Bus

A bus object is a handle-shaped value over the existing calls: `I2cBus(n)`,
`SpiBus(n, cs)`, `AdcPin(p)`, `PwmPin(p)`, `GpioPin(p, mode)`. Its one I²C
primitive is a **transaction**, which compiles to one BVM1 module:

```text
BusTransaction = { steps: [write(bytes) | sleep_ms(n) | poll(reg, mask, want, tries)]
                   result: none | read(write_bytes, n) | level | sample }
```

A module opens the bus, runs the steps and ends with `return_top`. The run uses
`RUN_FLAG_RESET_VM_BEFORE_RUN`, which frees the handle left by the previous
run (there is no `i2c.close` call). `n` is at most 32 and a module at most the
board's `max_program_bytes`; both are checked when the module is built.

`poll` uses only today's instructions (`i2c.write_u8`, `i2c.read_u8`,
`and_u32`, `eq_u32`, a jump). When it gives up, the module returns a `u8`
instead of the `bytes` result, so the host can tell the two apart.

The builder records, for each bytecode offset that can fault, which step it is.
When a run fails, the offset in the error payload becomes "reading register
0xD0 of the BME280 at 0x76 on bus 1".

### Driver

A driver is a state machine with no I/O, no clock, no allocation and no host
services:

```text
Driver::requirements()            -> features, buses, pins, value limits
Driver::begin(request)            -> Step
Driver::resume(Result<RunValue, BusFailure>) -> Step
Step = Run(BusTransaction) | Done(Reading) | Fail(DeviceError)
```

A `Reading` holds integers in fixed units and the raw bytes they came from.

| Driver | Part | Reading | Notes |
| --- | --- | --- | --- |
| `bme280` | temperature, pressure, humidity, I²C | `temperature_centi_c`, `pressure_pa`, `humidity_milli_pct` | Sequence, registers and the datasheet's 32-bit integer formulas as BVM24 `sensor-log`, so its known-answer test and oracle apply. A BMP280 (chip id 0x56–0x58) is `WrongChip` |
| `lsm6dsox` | accelerometer and gyroscope, I²C | `accel_micro_g[3]`, `gyro_milli_dps[3]`, `temperature_centi_c` | One 30-byte read from `CTRL1_XL` (0x10) to `OUTZ_H_A` (0x2D), so every sample also shows that the configuration still holds; if it does not, `ConfigLost` |
| `button` | switch on a GPIO | `pressed` | Polarity and pull are required arguments |
| `led` | LED on a GPIO or PWM pin | — | `on`, `off`; `brightness_permille` only on a PWM pin |
| `analog` | any divider on an ADC pin | `raw_u16`, `millivolts` | `reference_mv` is required unless the board table gives it |
| `servo` | hobby servo | — | **Cannot run on a real board today**: it needs a 50 Hz frame and 1–2 ms pulses, and no call sets the PWM frequency. The driver requires a `pwm_frequency` feature that no board has, so construction fails with `MissingFeature` (open question 3) |

Register addresses, scale factors and timing come from the data sheets and are
checked against the recorded revision when each driver is written. A scale not
derived from a data sheet value is a defect.

### Device

The object a user holds. It owns one driver, one board and its options, and
offers `read()` (or `on()`, `off()`). Rules, the same in every language:

- Construction names every option that changes a number: bus, address, range,
  data rate, polarity. Where a part has two addresses there is no default.
- An unknown option name is an error that lists the known ones.
- Units are in names: `period_ms`, `above_c`, `reference_mv`. There is no
  `period=` and no `threshold=`.
- A value outside its range is refused, not clamped or wrapped.
- Construction is inert. `open()` reads the chip id and calibration.
- The board, the clock and the sleeper are injected. Nothing reads a global
  port, `time.time` or an environment variable.

One board has one program slot, so a board serves one exchange at a time.
Several devices on one board share it through the board object, which keeps
transactions whole and in order (in Elixir, the `Board` process already does).

### Composition

Plain host code over streams of readings. Five operators, each pure, with
shared test vectors in `code/fixtures/board-vm/devices/`:

| Operator | Meaning |
| --- | --- |
| `every(period_ms, count)` | read on a schedule `start + k·period_ms` from the injected clock; a late sample is marked, never silently dropped. `count` may be explicit "forever" |
| `map(f)` | convert or pick a field |
| `moving_average(n)` | mean of the last `n`; emits nothing until it has `n` |
| `threshold(above_c / below_c, hysteresis_c)` | boolean with hysteresis, field and unit explicit |
| `changes()` | pass a value only when it differs from the previous one |

A `System` is a set of named devices plus pipelines, opened and closed
together. If one device fails to open, those already open are closed and the
error names the device. A failed read is an error item that ends the pipeline,
unless the user wrote a retry with a stated count. Nothing reuses a last good
value in place of a failed read.

## 2. One example, five languages

A BME280 on the Uno R4 WiFi's Qwiic bus (bus 1). Read once a second, average
four samples, light the pin-13 LED above 30 °C, stop after 60 samples. The
names below are the proposed API.

**Python** — context managers and iterators.

```python
def run(board, clock):
    with Bme280(board, bus=1, address=0x76) as env, Led(board, pin=13) as led:
        temps = every(env, period_ms=1000, count=60, clock=clock)
        for t in moving_average(temps.map(lambda r: r.temperature_c), 4):
            led.set(t > 30.0)
            print(f"{t:.2f} °C")
```

**Ruby** — blocks and `Enumerable`.

```ruby
def run(board, clock)
  Devices.open(board) do |d|
    env = d.bme280(bus: 1, address: 0x76)
    led = d.led(pin: 13)
    env.every(period_ms: 1000, count: 60, clock: clock)
       .lazy.map(&:temperature_c)
       .each_cons(4).map { |w| w.sum / w.size }
       .each do |t|
         led.set(t > 30.0)
         puts format("%.2f °C", t)
       end
  end
end
```

**Elixir** — a supervised process per device and a `Stream`.

```elixir
def run(board, clock) do
  {:ok, env} = Bme280.start_link(board: board, bus: 1, address: 0x76)
  {:ok, led} = Led.start_link(board: board, pin: 13)

  env
  |> Devices.stream(period_ms: 1000, count: 60, clock: clock)
  |> Stream.map(fn {:ok, r} -> r.temperature_c end)
  |> Stream.chunk_every(4, 1, :discard)
  |> Enum.each(fn w ->
    t = Enum.sum(w) / 4
    :ok = Led.set(led, t > 30.0)
    IO.puts("#{Float.round(t, 2)} °C")
  end)
end
```

Device calls return `{:ok, _}` or `{:error, _}`. In this example an error item
matches no clause and crashes the caller, as an OTP program expects.

**Lua** — closures and a coroutine iterator.

```lua
local function run(board, clock)
  local env = devices.bme280(board, { bus = 1, address = 0x76 })
  local led = devices.led(board, { pin = 13 })
  env:open(); led:open()
  local temps = devices.map(
    devices.every(env, { period_ms = 1000, count = 60, clock = clock }),
    function(r) return r.temperature_c end)
  for t in devices.moving_average(temps, 4) do
    led:set(t > 30.0)
    print(string.format("%.2f °C", t))
  end
  env:close(); led:close()
end
```

Lua raises the same error tables as `board_vm_session` today.

**AWK** — line-oriented over the CLI. AWK has no objects or iterators, so a
device has a name and the pipeline is a loop with library helpers.

```awk
BEGIN {
    bvm_check(bvm_open(config))
    bvm_check(bvm_device("env", "bme280", "bus=1 address=0x76"))
    bvm_check(bvm_device("led", "led", "pin=13"))
    for (i = 0; i < 60; i++) {
        bvm_check(bvm_every("env", 1000, i))      # wait, then read
        t = bvm_moving_average("temps", bvm_field("temperature_centi_c") / 100, 4)
        if (t == "") continue                     # not four samples yet
        bvm_check(bvm_set("led", t > 30))
        printf "%.2f °C\n", t
    }
    bvm_check(bvm_close())
}
```

The application boundary (opening the port, choosing the clock) is outside
`run`, so the same code runs against a serial board or the virtual board.

## 3. Where work runs

| | Device pipeline (`every`, `read`) | Rule (`board.deploy`) |
| --- | --- | --- |
| Runs on | host; one transaction per module | board; one module with a loop |
| Each sample | upload and run over the link | no link traffic |
| Conversion and filters | any, in the user's language | only today's integer instructions |
| Rate and jitter | set by the link and the host | set by the board |
| Host unplugged | stops | continues only if stored or ejected |
| Results | every reading | **one** value when it halts |

A rule is data, not a closure. The host language cannot smuggle its own
functions into it:

```python
rule = when(Analog(pin="A0")).above_raw(40_000).set(Led(pin=13))
board.deploy(rule.every(period_ms=10).repeat(1000))     # returns a count
print(rule.plan())                                      # every step, "on board"
```

V1 rules, using only today's instructions: mirror or debounce a button onto an
output; wait for a press with a bound; compare an ADC sample against a
constant raw code and drive a GPIO; pass an ADC sample to a PWM duty; blink.
Physical units in a rule are converted to raw codes by the host when it builds
the rule, and `plan()` shows the code it chose.

**Not in V1, and each needs the owner's approval of VM work:**

| Wanted on the board | Needs |
| --- | --- |
| BME280 or LSM6DSOX conversion, threshold on °C | BVM24 D1 (read a byte), D3 (divide), D4 (arithmetic shift) |
| A computed PWM duty or delay (servo sweep, control loop) | BVM24 D2 (narrow to `u16`) |
| Sample at a fixed rate and stream readings back | BVM24 D5 (`program.emit_event`) |

Asking for one of these today fails when the rule is built, naming the missing
addition. It never falls back to host execution.

## 4. Ejection

A system ejects only as its rules. Ejecting a `System` that has a host
pipeline is refused, listing the pipelines.

A rule ejects when `native_c` admits its module, which today means:

- only `gpio.*`, `time.sleep_ms` and `time.now_ms`, so **button and LED rules
  eject; ADC, PWM, I²C and SPI rules do not** until BVM24 D7;
- every pin a constant proven by admission (BVM22 `Shipping` policy);
- no `push_bytes`, no persistent handles, every handle closed at every exit
  (the rule compiler emits `gpio.close`);
- the single return value is the only report.

`rule.plan()` says "ejects" or gives the first reason it does not, before the
user tries. V1 ejects a rule by handing its module to the existing
`board-vm-eject`; drivers add no second code generator.

## 5. Errors and faults

One taxonomy, raised as exceptions (Python, Ruby), tagged tuples (Elixir),
error tables (Lua) and `BVM_ERROR_KIND` (AWK). Every error carries the device
name, part, bus or pin, operation and, when there is one, the board's code,
message and bytecode offset.

| Kind | When | Detected |
| --- | --- | --- |
| `config` | unknown option, missing option, value out of range, bad pin, bus or address, pin or address used twice | host, before upload |
| `unsupported_board` | unknown board id or missing feature | host, before upload |
| `bus` | a bus call faulted. `cause` is `unknown` until BVM24 D6, then `nack`, `timeout` or `stuck` | board |
| `wrong_chip` | chip id differs; carries expected and found | driver |
| `calibration` | blank or impossible calibration block | driver |
| `not_ready` | a bounded poll gave up, or the BME280 returns its "no measurement" code | board, driver |
| `out_of_range` | a converted value outside the part's data-sheet range; raw bytes attached | driver |
| `config_lost` | the part's configuration no longer matches (LSM6DSOX power-cycled or swapped) | driver |
| `malformed_reading` | run value of the wrong type or length | driver |
| `link` | timeout, closed port, bad frame, error reply to an upload | client |
| `closed` | use after `close()` or after a `link` error | library |

- **Unplugged** is not a kind of its own. The board sees a failed or
  nonsensical transfer and the library reports that (`bus`, `wrong_chip`,
  `calibration`). It does not claim a physical cause (BVM18).
- **Board reset** cannot be told from a link fault today. After a `link`
  error every device on that board is `closed`, and reopening reads chip ids
  and calibration again. A `board_reset` kind waits for a per-boot nonce
  (open question 4).
- After a `bus` error the library resets the VM before the next transaction.
- No retry, default value or cached reading happens unless the user asked.

## 6. Fakes and the virtual board

### One implementation

```text
 Python / Ruby / Elixir tests          Lua / AWK tests
        │ native extension                  │ board-vm-session, sim://
        ▼                                   ▼
                  board-vm-virtual          (std, host only)
     board-vm-device + board-vm-runtime     the firmware's own code
                     VirtualHal             board profile: features, pins, limits
                        │
              board-vm-fake-peripherals     (no_std) FakeBus, parts, fault plans
```

`board-vm-fake-peripherals` is **BVM24's crate**, not a second one: its
`I2cTarget`, `SpiTarget`, `FakeBus`, `Bme280`, `Lsm6dsox`, `AnalogSource`,
`EdgeSchedule` and `FaultPlan`, with the same rules (no clock, file or
environment; time is an argument). Whichever of BVM24 step 3 and item F1 below
is built first creates it; the other extends it. This spec adds a `Button`
(press schedule with seeded bounce), an `Led` (records level and duty) and a
`Servo` (records pulse widths, and rejects a frame that is not one a servo
accepts). BVM24's host-only rule applies to both new crates: no firmware image
links them.

`board-vm-virtual` is new. It takes the Elixir NIF's `SimHal` and virtual board
out of that crate, adds `FakeBus`, and becomes the only virtual board: `sim://`
in `board-vm-session` uses it (so values come back), the Elixir NIF wraps it,
and Python and Ruby extensions expose it as a transport object with
`transact(frame)`. The NIF's own `SimHal` is deleted.

### Scenarios

A scenario is a small text, passed in as a string. The library reads no file;
the session program reads the one a test names on its command line.

```text
board uno-r4-wifi
i2c 1 0x76 bme280  seed=7 temperature_centi_c=2900..3100
i2c 1 0x6a lsm6dsox seed=11
gpio 2 button press_at_ms=100,900 bounce_us=500
adc A0 ramp 0..65535 step=256
fault i2c 1 0x76 nack at_transaction=5 count=1
```

Unknown words and keys are refused. The same scenario and seed give the same
bytes on every run. Tests read back what the parts saw (bus log, LED history,
servo pulses) through the virtual board's event list.

### It must not be kinder than a real board

A client tested only against a simulator misses what firmware does (see
`lessons.d`). So the virtual board takes a board profile and keeps its limits
(features, pins, buses, frame and program size, handles) and its **error
mapping**: with the `uno-r4-wifi` profile a NACK comes back as
`UnsupportedMode`, as on the real board today, not as a typed NACK. When D6
changes the firmware, the profile changes in the same pull request.

### Faults from both sides

| From above (user code) | Expected | Then |
| --- | --- | --- |
| Misspelled option, `period=` for `period_ms=` | `config`, lists valid names; nothing sent | corrected call works |
| Threshold in °C where the value is in hundredths; `above_c=3000` | `config`: outside the part's range | — |
| Bus 7, address 0x80, LED on a reserved pin, two devices at one address | `config`; nothing sent | — |
| `read` before `open`, after `close` | `closed` | `open` works |
| Sensor on an ESP32 profile | `unsupported_board` naming `i2c`; nothing sent | — |

| From below (bus and link) | Expected | Then |
| --- | --- | --- |
| No device; NACK once at sample `k` | `bus`; earlier readings delivered; no later effect | fault cleared: reopen, read matches |
| BMP280, 0x00 or 0xFF as chip id | `wrong_chip` | right part: opens |
| Calibration all 0x00 or 0xFF | `calibration`; no division by zero | — |
| `measuring` never clears | `not_ready` after exactly the bound | clears: next read works |
| Raw values beyond range; "no measurement" code | `out_of_range`; `not_ready` | next sample normal |
| Sensor power-cycled between reads | `config_lost` (LSM6DSOX); BME280 rewrites its settings every read | reopen |
| Frozen or random bytes (seeded, many cases) | values equal the oracle's, or a typed error; never a crash | — |
| Dropped, corrupted or late frame; board gone | `link`, then `closed` | reconnect and reopen |

Clock stretching and bus lock-up (BVM24 F5–F7) need a port that has a timeout;
they are asserted against the fake bus now and against ports when D6 lands.

## 7. Capabilities

Each driver declares `requirements()`, for example
`features: [i2c, time], buses: [i2c n], max_read: 26`. Constructing a device
checks them against a **board profile** that is passed in:

```text
BoardProfile { board_id, supports(feature), bus(kind, n), pin(p), limits }
```

- Features come from the BVM22 bit set in `HELLO_ACK`. Until BVM22 lands they
  come from the host target registry keyed by the `HELLO` board id. The Uno
  R4's `CAPS_REPORT` does not fit its frame (BVM22), so it is not the source.
- Pins and buses come from the host tables (BVM22 §3), with constant pins
  proven, never the computed-pin opt-in.
- The check is one Rust function used by every client, so five languages
  cannot disagree.
- The board still refuses at upload. A board that accepts less than the
  profile promised is `unsupported_board` and ends the session.

Repository capabilities (CLAUDE.md rules 17–20): the driver and fake crates
declare none. Each language device package declares only what it uses; the
transport, clock and sleeper are injected, and no test patches a module.

Session protocol (BVM04h) additions, needed by Lua and AWK: a
`push_bytes:<hex>` assembly word; the bytecode offset on error lines; verbs
`device`, `read`, `set`, `deploy` that run the Rust driver inside the session
program; and `sim` verbs that are refused on any other endpoint. Python, Ruby
and Elixir bind `board-vm-drivers` in their native extensions and run its
modules through their own transports.

## 8. Testing bar

Every package: line coverage at least **95%**, enforced by its own `BUILD`
(no new CI job); README; `CHANGELOG.d/`; literate comments; every example in a
README or this spec run as a test against the virtual board.

| Package | Unit | Property (seeded, no new dependency required) | Faults | Coverage tool |
| --- | --- | --- | --- | --- |
| Rust crates | per driver, known-answer tests | any bytes to any driver state: typed result, no panic; module builder output always validates | both tables of §6 | llvm-cov scoped to the crate |
| Python | unittest | operators against a naive model | both tables | coverage.py |
| Ruby | minitest | same | both tables | SimpleCov |
| Elixir | ExUnit | same, plus process crash and restart | both tables | `mix test --cover`, threshold 95 |
| Lua | busted | same | both tables | luacov |
| AWK | `tests/run.sh` | same | both tables | `tests/instrument.awk` (line coverage only, stated) |

**Conformance.** For each scenario, a checked-in transcript lists the modules
sent and the readings returned. Every language replays it and must produce
byte-identical modules and equal readings. Negative controls: a changed
calibration byte, a dropped transaction and a reordered one must each fail.

## 9. Work breakdown

One pull request each, in this order. Rust items first because five languages
stand on them. "Done" always includes §8's bar for the code touched.

| # | Item | Needs | Done when |
| --- | --- | --- | --- |
| F1 | `board-vm-fake-peripherals`: `FakeBus`, `Bme280`, `Lsm6dsox`, button, LED, servo, analog source, `FaultPlan` | — | Each model has register-level tests; same seed gives same bytes; every fault fires at its index and clears |
| F2 | `board-vm-virtual`: virtual board over `board-vm-device`, profiles, scenario parser; Elixir NIF and `sim://` use it | F1 | Elixir tests pass unchanged in meaning; `sim://` returns an I²C read's bytes; the old `SimHal` is gone; a profile test shows Uno-style error mapping and the ESP32 profile refusing `i2c` |
| F3 | Session: `push_bytes`, error offset | F2 | Lua/AWK run an `i2c.transfer` by `upload .. asm` against `sim://` |
| D1 | `board-vm-drivers`: transaction builder, requirements check, `bme280`, `lsm6dsox`; conformance transcripts | F2 | Known-answer test passes; transcripts checked in; §6 sensor rows pass in Rust |
| D2 | `button`, `led`, `analog`, `servo` drivers and the rule compiler | D1 | Each V1 rule runs on the virtual board; GPIO rules pass `eject_native_c`; others report why not |
| P1 | Python: bindings, virtual board transport, `python/board-vm-devices`, the §2 example, logger, threshold alarm, IMU-driven LED | D1, D2 | Transcripts and §6 pass; coverage ≥95%; a custom driver written only on the bus layer works |
| S1 | Session verbs `device`, `read`, `set`, `deploy`, `sim` | D1, D2 | Each verb and each error kind tested over the line protocol; `sim` refused on a serial endpoint |
| R1 | Ruby package and examples | P1 (API settled) | as P1 |
| E1 | Elixir package and examples | P1 | as P1, plus supervision: a `link` error restarts and reopens |
| L1 | Lua package and examples | S1 | as P1 |
| A1 | AWK library and examples | S1 | as P1; `tests/lint.awk` clean |
| C1 | Switch the profile to BVM22's feature bits | BVM22 step 3 | Registry lookup deleted; disagreement test passes |
| H1 | Hardware runs on the Uno R4 WiFi, then other boards as their ports gain I²C | sensors (#24177) | Chip ids, readings and the NACK path recorded as evidence; differences from the fakes fixed in the fakes |

Waiting on the owner, not scheduled: typed bus errors (BVM24 D6), on-board
conversion and streaming (D1–D5), ejecting bus calls (D7), a PWM frequency
call, a per-boot nonce.

## Open questions for the owner

1. **Drivers in Rust (decision 1)?** The alternative is five driver
   implementations held together by the conformance transcripts. It reads more
   like "built in high-level languages", and costs five copies of every
   compensation formula and every fix. Recommendation: Rust, with the bus layer
   open so users write their own drivers in their language.
2. **Approve BVM24 D6 (typed bus errors) first?** Without it a NACK, a timeout
   and a stuck bus are one "unknown" error. Recommendation: yes; it is small
   and every driver benefits. Then D1–D5 for on-board sensing.
3. **Servo.** Add a PWM frequency (or pulse-width) call and feature bit, or
   leave the servo out of V1? Recommendation: add `pwm.write_us(pin, pulse_us,
   period_us)`.
4. **Reset detection.** Add a per-boot nonce or boot counter to `HELLO_ACK`, so
   `board_reset` can be reported?
5. **ESP32 and Pico I²C, ADC and PWM.** Sensors run only on the Uno R4 until
   those ports are written. Schedule that port work next to this?
