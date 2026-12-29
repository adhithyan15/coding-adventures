# BVM26 — Device abstractions: sensors, drivers and composed systems

**Status:** proposed design, 2026-12-28, revised after its first review. Docs
only; nothing here is implemented. The owner asked for the feature (issue
#24180). Parts marked **pending owner approval** are proposals;
[Open questions](#open-questions-for-the-owner) lists them all.
**Extends:** [BVM18](BVM18-board-profiles-and-peripheral-drivers.md) (profiles
and drivers), [BVM04](BVM04-board-vm-host-sdks.md) (host SDKs), BVM04g
(Elixir), BVM04h (session protocol).
**Depends on:** [BVM22](BVM22-static-capability-tables.md) (feature bits and
release rules, on branch `claude/board-vm-static-capabilities`) and
[BVM24](BVM24-bus-sensor-and-interrupt-workloads.md) (fake peripherals and VM
additions D1–D9, on branch `claude/board-vm-sensor-workloads`; **D1–D9 are not
approved**). Both links resolve once those branches merge.

**Scope.** Python, Ruby, Elixir, Lua and AWK. The TypeScript, Go, Java, C# and
C clients are out of scope. So are displays: a 128×64 OLED frame is 1,024
bytes, at least 32 bus writes of 32 bytes, each a round trip, so a useful
display driver has to run on the board (BVM18 remains its home). SPI parts and
servos are also not in V1: no V1 part uses SPI, and no call sets a PWM pulse
width.

**A change of direction.** BVM15 and BVM18 plan a *device-language frontend*:
a user's Python or Ruby function compiled into bytecode that runs on the
board. BVM26 is **host orchestration**: the user's program runs on the host and
sends one short module per bus operation. It does not replace that frontend; it
is what can be built on today's calls, and its drivers and fakes can be reused
by it later.

## The idea

A person should be able to say "give me the temperature" or "light the LED
when it is too hot", in Python, Ruby, Elixir, Lua or AWK, without writing I²C
register reads or compensation arithmetic.

Think of four floors in a building. Each floor talks only to the one below:

```text
 4  composition   schedule, filter, threshold, several devices   (your language)
 3  device        a typed object: temperature in °C, g, pressed  (your language)
 2  driver        one part's register map and arithmetic         (Rust, once)
 1  bus           I²C / ADC / PWM / GPIO operations              (Board VM calls)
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
- Every I²C failure on the Uno R4 is `HalError::UnsupportedMode`, and the
  board maps every runtime error except a board fault or invalid bytecode to
  error `0x0200`. A missing sensor reaches the host as "runtime rejected
  program" with the bytecode offset of the failing call. No timeout is
  configured on `Wire`.
- The fakes: `board-vm-loopback` (behind `sim://`) runs GPIO and time and
  returns no values. A second `SimHal` lives inside the Elixir NIF crate.
  Ruby and Python tests script replies by hand (`fake_board.rb`,
  `pty_board.py`). None has an I²C bus.
- The board nonce is a constant in each firmware, so a host cannot tell from
  `HELLO` that a board has reset. BVM22 §3 relies on a changed nonce and has
  the same hole.

**So the sensor drivers in this spec work on real hardware only on the Uno R4
WiFi today.** GPIO devices (button, LED) work on all three boards. I²C, ADC and
PWM on the ESP32 and Pico are port work (items PT1 and PT2).

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | Where drivers live | One Rust crate, `board-vm-drivers`; languages do not copy register maps or compensation arithmetic |
| 2 | How a driver talks to a board | Sans-I/O: it returns the next bus transaction and is handed the result; each client's transport carries the module |
| 3 | User-written drivers | The same bus transaction is exposed in all five languages, with a scripted fake part to test against |
| 4 | Where conversion runs | On the host in V1; nothing in V1 needs an unapproved VM instruction |
| 5 | What runs on the board | Only a **rule** the user deploys explicitly |
| 6 | Authority | A device receives one sealed handle for one bus address or one pin, not the board |
| 7 | Capabilities | Feature bits from `HELLO_ACK` (BVM22) and BVM22's shared `admit`; no other source |
| 8 | Fakes | One Rust bus model; one virtual board running the firmware's dispatcher, interpreter and HAL adapters |
| 9 | Errors | One taxonomy; a cause the board cannot report is not guessed |
| 10 | Holding outputs and re-running programs | Session-held resources and a RAM program cache, **pending owner approval** |

## Two limits that shape the design

### Outputs are not held between transactions

`led.set(True)` then `env.read()` are two programs on the board. Today the LED
stays on **by accident**: `PROGRAM_BEGIN` resets the VM, but `gpio_close` is a
no-op on all three ports and PWM is never released. BVM22 fixes both: its
release table releases everything on `STOP`, `RESET_VM`, `PROGRAM_BEGIN`, a
reset-flagged `RUN` and a halt without keep, and a closed pin must return to
undriven. The read then turns the LED off. The Elixir `SimHal` already removes
a pin on close.

**Proposed, pending owner approval:**

- **(a) Session-held resources.** A resource class that survives
  `PROGRAM_BEGIN` and a reset-flagged `RUN`. Only `STOP`, `RESET_VM`, a new
  session (`HELLO`) or a fault releases it, so a failed sensor read still turns
  outputs off. A new BVM22 feature bit, `held_resources`, says a board has it.
  The encoding belongs to a BVM22/BVM03 change.
- **(b) A RAM program cache.** Several program slots keyed by program id and
  CRC: upload once, then `RUN` with keep, one exchange per operation.

**Until (a) exists** an actuator holds its value only until the next
transaction on that board. The library does not hide this by re-writing the
pin in every module, which glitches it. On a board without `held_resources`, a
`System` with both an actuator and any other device is refused with
`unsupported_board` ("outputs are not held"); a single actuator used alone,
and a rule, work. The examples below assume (a).

Rejected: putting the whole system on the board (needs BVM24 D5 and on-board
conversion).

### Each operation costs round trips

| Operation | Exchanges |
| --- | --- |
| One transaction (`PROGRAM_BEGIN`, chunk, `PROGRAM_END`, `RUN`) | 4, more for a long module |
| Re-`RUN` of the module already in the slot (works today) | 1 |
| BME280 `open()` | 12–18 |
| §2's loop, per tick (two reads, the clock check, one `set`) | about 16 |
| The same with (b) | about 4 |

The executor re-runs by id when the slot already holds the identical module
(it remembers the CRC, and forgets it after any error or deploy). `plan()`
reports exchanges per operation, and `every` marks ticks late rather than
pretending to keep a period it cannot.

No latency has been measured. As arithmetic only: if one uncached transaction
moves about 200 bytes, a 115,200-baud link spends about 17 ms on it, so an
IMU-driven LED (one read, one write) is **at most about 25–30 updates a
second**, and fewer once host and board time are added. Item H1 measures it per
transport.

## 1. Layers

### Handles: authority is per part

```text
board.i2c(1).device(0x76)          one address on one bus
board.pin(13).output()             one pin, one mode
board.pin("A0").analog()
```

Each call returns a sealed handle that can be claimed **once**. A device
accepts only handles, never the board (CLAUDE.md rules 16 and 18). The
executor, in Rust, checks every transaction a driver asks for against the
grant (bus, address, pins) before building a module. In a dynamic language a
seal stops mistakes; it is not a sandbox.

Claims go through BVM18's resource plan, which also covers bus routes: on the
Uno R4 WiFi, pin 13 is SPI's SCK and A4/A5 are I²C bus 0, so a plan that claims
both uses of a pin is refused. Every generated module then passes BVM22's
shared `admit` (`Interactive`; `Shipping` for a stored or ejected rule). The
board profile is resolved from `HELLO_ACK` and the host table for that board
id; it is not passed in separately.

### Bus

The one I²C primitive is a **transaction**, the same in all five languages:

```text
BusTransaction = { steps: [write(bytes) | sleep_ms(n) | poll(reg, mask, want, tries)]
                   result: none | read(write_bytes, n) | level | sample }
```

It compiles to one BVM1 module: open the bus, run the steps, `return_top`, run
with the reset flag (there is no `i2c.close` call). `n` is at most 32; the
module's size is at most the board's `max_program_bytes`; a loop body over 127
bytes is refused with `rule_too_large`. `poll` uses only today's instructions;
when it gives up, the module returns a `u8` instead of the `bytes` result. The
builder records which step each faulting offset belongs to, so an error says
"reading register 0xD0 at 0x76 on bus 1".

`board.i2c(1).scan()` probes addresses 0x08–0x77, one transaction each, because
an absent device faults the program. It is slow (112 transactions), needs the
whole bus, and until D6 can only report "answered" or "did not".

### Driver

A state machine with no I/O, clock, allocation or host services:

```text
Driver::requirements()  -> features, buses, pins, limits
Driver::begin(request)  -> Step
Driver::resume(result)  -> Step
Step = Run(BusTransaction) | Done(Reading) | Fail(DeviceError)
```

| Driver | Part | Notes |
| --- | --- | --- |
| `bme280` | temperature, pressure, humidity | Sequence and the data sheet's 32-bit integer formulas as BVM24 `sensor-log`. A BMP280 (chip id 0x56–0x58) is `wrong_chip` |
| `lsm6dsox` | accelerometer, gyroscope, temperature | Sets block data update and address auto-increment. One 30-byte read from 0x10 to 0x2D, so each sample shows that the configuration still holds (`config_lost` if not). The range covers 0x1A–0x1D, interrupt-source registers that may clear on read: confirm in the data sheet, and split the read if it matters |
| `button` | switch on a GPIO | Polarity and pull required. **A polled button misses a press shorter than the poll period** |
| `led` | LED on a GPIO or PWM pin | Polarity required; `brightness_permille` only on a PWM handle |
| `analog` | divider on an ADC pin | `reference_mv` required unless the board table gives it |

Registers, scale factors and timing are checked against the recorded data
sheet revision when each driver is written. The independent oracle for the
compensation arithmetic is BVM24's `oracle.py` (which uses no Board VM code),
anchored on the BMP280 data sheet's worked example and cross-checked against
the data sheet's floating-point formulas.

### Device, reading and kinds

A device is one driver, one handle and its options.

- Construction names every option that changes a number. An unknown name is an
  error that lists the known ones. There is no default address.
- Units are in names (`period_ms`, `above_c`, `reference_mv`). A value outside
  its range is refused, not clamped.
- Construction is inert; `open()` reads the chip id and calibration.
- Clock and sleeper are injected.

A **Reading** is uniform: `channel -> (integer, unit, scale)`, for example
`temperature -> (2345, "degC", 100)`, plus `requested_ms` and `received_ms`
from the injected host clock, and the raw bytes. Typed accessors such as
`temperature_c` or `accel_z_g` are sugar computed in each language and held to
shared vectors.

**Kind interfaces** let a part be swapped without changing a pipeline:

| Kind | Channels |
| --- | --- |
| `Thermometer` | `temperature` |
| `Accelerometer` | `accel_x`, `accel_y`, `accel_z` |
| `Switch` | `pressed` |

### Composition

The core is a **tick scheduler**, which also works in AWK:

```text
system.every(period_ms, [names], count) -> snapshot, snapshot, ...
snapshot = { tick, scheduled_ms, readings: name -> Reading }   | missed
```

Devices are read in the order named, one at a time. A slot that has already
passed yields a `missed` item; there is no catch-up burst. `count` may be an
explicit "forever".

Operators are small state machines with one method, `push(input) -> output or
nothing`, so the same names work inside any loop; languages may add stream
forms as sugar. Their vectors live in `code/fixtures/board-vm/devices/`.

| Operator | Meaning |
| --- | --- |
| `map(f)` | convert or pick a channel |
| `moving_average(channel, n)` | mean of the last `n`, rounded toward minus infinity; nothing until it has `n` |
| `threshold(channel, above_c, below_c)` | boolean with hysteresis; the bound's name carries the unit (`above_g`, `above_mv`) |
| `changes()` | pass a value only when it differs from the previous one |
| `zip(a, b)` / `latest(a, b)` | pair values tick by tick, or by the newest of each |
| `retry(count, backoff_ms)` | re-read a failed device a stated number of times |

### Failure policy

A `System` opens and closes its devices together.

- `on_error` is explicit: `stop` (default) or `skip` (the snapshot carries the
  error for that device and the schedule continues). No cached reading ever
  replaces a failed one.
- Each actuator declares a **safe state**. When a system stops for any reason
  it drives every actuator to it, if the link is alive, then closes. `close()`
  writes 0 to a PWM output explicitly before releasing it.
- Errors during close are collected and reported with the original error,
  never instead of it. If one device fails to open, those already open are
  closed.
- With the link gone the host can do nothing to an output. A board-side
  link-loss deadman is open question 8.

## 2. One example, five languages

Uno R4 WiFi: a BME280 and an LSM6DSOX on the Qwiic bus (bus 1), an LED on pin
13. Once a second, light the LED if the four-sample mean temperature is above
30.0 °C (off below 29.5) or the board is tipped (z acceleration under 0.5 g).
Stop after 60 ticks. The names are the proposed API; needs `held_resources`.

**Python**

```python
def run(board, clock):
    i2c = board.i2c(1)
    with System(clock=clock, on_error="stop") as s:
        s.add("env", Bme280(i2c.device(0x76)))
        s.add("imu", Lsm6dsox(i2c.device(0x6A), accel_range_g=2,
                              gyro_range_dps=250, rate_hz=104))
        led = s.add("led", Led(board.pin(13).output(), active="high", safe="off"))
        mean = moving_average("temperature", 4)
        warm = threshold("temperature", above_c=30.0, below_c=29.5)
        for tick in s.every(period_ms=1000, names=["env", "imu"], count=60):
            if tick.missed:
                continue
            t = mean.push(tick["env"])
            if t is None:
                continue
            led.set(warm.push(t) or tick["imu"].accel_z_g < 0.5)
            print(f"{t.temperature_c:.2f} °C")
```

**Ruby**

```ruby
def run(board, clock)
  i2c = board.i2c(1)
  Devices::System.open(clock: clock, on_error: :stop) do |s|
    s.add(:env, Devices::Bme280.new(i2c.device(0x76)))
    s.add(:imu, Devices::Lsm6dsox.new(i2c.device(0x6A), accel_range_g: 2,
                                      gyro_range_dps: 250, rate_hz: 104))
    led = s.add(:led, Devices::Led.new(board.pin(13).output, active: :high, safe: :off))
    mean = Devices.moving_average(:temperature, 4)
    warm = Devices.threshold(:temperature, above_c: 30.0, below_c: 29.5)
    s.every(period_ms: 1000, names: %i[env imu], count: 60) do |tick|
      next if tick.missed?
      t = mean.push(tick[:env]) or next
      led.set(warm.push(t) || tick[:imu].accel_z_g < 0.5)
      puts format("%.2f °C", t.temperature_c)
    end
  end
end
```

**Elixir** — the system is a supervised process; operators are immutable
values. The module is `DeviceSystem`, so it does not shadow `System`.

```elixir
def run(board, clock) do
  i2c = Board.i2c(board, 1)

  DeviceSystem.with_system([clock: clock, on_error: :stop], fn s ->
    :ok = DeviceSystem.add(s, :env, {Bme280, i2c: I2c.device(i2c, 0x76)})
    :ok = DeviceSystem.add(s, :imu, {Lsm6dsox, i2c: I2c.device(i2c, 0x6A),
                                     accel_range_g: 2, gyro_range_dps: 250, rate_hz: 104})
    :ok = DeviceSystem.add(s, :led, {Led, pin: Board.output(board, 13),
                                     active: :high, safe: :off})

    ops = {Op.moving_average(:temperature, 4),
           Op.threshold(:temperature, above_c: 30.0, below_c: 29.5)}

    s
    |> DeviceSystem.every(period_ms: 1000, names: [:env, :imu], count: 60)
    |> Enum.reduce(ops, fn
      :missed, ops ->
        ops

      {:ok, tick}, {mean, warm} ->
        case Op.push(mean, tick.env) do
          {mean, nil} ->
            {mean, warm}

          {mean, t} ->
            {warm, hot} = Op.push(warm, t)
            :ok = DeviceSystem.set(s, :led, hot or Reading.accel_z_g(tick.imu) < 0.5)
            IO.puts("#{Reading.temperature_c(t)} °C")
            {mean, warm}
        end
    end)
  end)
end
```

A `link` error crashes the system process; its supervisor restarts it with a
backoff and a restart intensity limit, so a missing board cannot spin.

**Lua** — `devices.with` closes on every exit, including an error.

```lua
local function run(board, clock)
  local i2c = board:i2c(1)
  devices.with({ clock = clock, on_error = "stop" }, function(s)
    s:add("env", devices.bme280(i2c:device(0x76)))
    s:add("imu", devices.lsm6dsox(i2c:device(0x6a),
      { accel_range_g = 2, gyro_range_dps = 250, rate_hz = 104 }))
    local led = s:add("led", devices.led(board:pin(13):output(),
      { active = "high", safe = "off" }))
    local mean = devices.moving_average("temperature", 4)
    local warm = devices.threshold("temperature", { above_c = 30.0, below_c = 29.5 })
    for tick in s:every({ period_ms = 1000, names = { "env", "imu" }, count = 60 }) do
      local t = not tick.missed and mean:push(tick.env)
      if t then
        led:set(warm:push(t) or tick.imu.accel_z_g < 0.5)
        print(string.format("%.2f °C", t.temperature_c))
      end
    end
  end)
end
```

**AWK** — names instead of objects. Every exit path closes the system:
`bvm_system_close` is safe to call twice, and `END` runs it after any `exit`.

```awk
BEGIN {
    bvm_check(bvm_open(config))
    bvm_check(bvm_device("env", "bme280", "i2c=1 address=0x76"))
    bvm_check(bvm_device("imu", "lsm6dsox", "i2c=1 address=0x6a accel_range_g=2 gyro_range_dps=250 rate_hz=104"))
    bvm_check(bvm_device("led", "led", "pin=13 active=high safe=off"))
    bvm_check(bvm_system("on_error=stop"))
    while (bvm_tick(1000, "env imu", 60)) {
        if (bvm_field("missed")) continue
        if (!bvm_moving_average("mean", "env.temperature", 4)) continue
        hot = bvm_threshold("warm", "mean.temperature", "above_c=30.0 below_c=29.5")
        z = bvm_field("imu.accel_z") / bvm_field("imu.accel_z.scale")
        bvm_check(bvm_set("led", hot || z < 0.5))
        printf "%.2f °C\n", bvm_field("mean.temperature") / bvm_field("mean.temperature.scale")
    }
    exit 0                              # run END without reading any input
}
END { bvm_system_close(); bvm_close() }
```

The application boundary (opening the port, choosing the clock) is outside
`run`, so the same code drives a serial board or the virtual board.

## 3. Where work runs

| | Device pipeline | Rule (`board.deploy`) |
| --- | --- | --- |
| Runs on | host; one transaction per module | board; one module with a loop |
| Conversion and filters | any | today's integer instructions only |
| Rate and jitter | set by the link | set by the board |
| Results | every reading | at most **one** value, at halt |

No call moves work from one to the other. A rule is data, not a closure:

```python
rule = when(Analog(board.pin("A0").analog(), reference_mv=5000)) \
    .above_raw(40_000).set(Led(board.pin(13).output(), active="high", safe="off"))
board.deploy(rule.loop(pause_ms=10, times=1000), mode="foreground")
```

`pause_ms` is a **pause between iterations**, not a period: `time.sleep_ms`
takes a `u16` (65,535 ms at most), and computing the time remaining in a period
needs BVM24 D2.

| Mode | Behaviour | Stopping | `forever` |
| --- | --- | --- | --- |
| `foreground` | the host waits for the halt and gets the value | not possible mid-run; bounded by `times` | refused |
| `background` | needs firmware that polls the run; refused where it does not | `rule.stop()` sends `STOP`, which releases outputs | allowed |
| `stored` | `STORE_PROGRAM` after `Shipping` admission; may autorun at boot | `STOP`, or storing something else | allowed |

While a rule occupies the board, any device operation on that board fails with
`busy`; uploading would silently end the rule. The host sets the instruction
budget from the loop bound and reports a run that exhausts it as an error.

V1 rules: mirror or debounce a button onto an output; wait for a press with a
bound; compare an ADC sample with a constant raw code and drive a GPIO; pass an
ADC sample to a PWM duty; blink. Physical units are converted to raw codes by
the host when the rule is built, and `plan()` shows the code chosen.

| Wanted on the board | Needs (**not approved**) |
| --- | --- |
| Sensor conversion, a threshold in °C | BVM24 D1, D3, D4 |
| A computed PWM duty or delay | BVM24 D2 |
| Sampling at a fixed rate and streaming back | BVM24 D5 |

Asking for one fails when the rule is built, naming what is missing.

**The bytecode translator (BVM25).** A translating runtime is being designed
separately; no BVM25 text was available to this spec. Whatever it becomes, it
must (i) report faults at **original** bytecode offsets, with a conformance
test, since errors here are named by offset; (ii) make `max_program_bytes`
checks model the translated size; (iii) be run by the virtual board too; and
(iv) be sequenced with D1–D4, which add instructions it must translate.

## 4. Ejection

A system ejects only as its rules; ejecting a `System` with a host pipeline is
refused, listing the pipelines. A rule ejects when `native_c` admits its
module, which today means: only `gpio.*`, `time.sleep_ms` and `time.now_ms`
(**button and LED rules; not ADC, PWM or I²C until D7**), constant pins proven
under BVM22 `Shipping`, no `push_bytes`, no persistent handles, every handle
closed. `plan()` says "ejects" or gives the first reason it does not. Ejection
uses `board-vm-eject`; drivers add no second code generator.

## 5. Errors

One taxonomy: exceptions (Python, Ruby), tagged tuples (Elixir), error tables
(Lua), `BVM_ERROR_KIND` (AWK). Every error carries the device, part, bus or
pin, operation, any board code, message and offset, and
**`effect: not_sent | unknown`** (whether the board may have acted).

| Kind | When | Effect | Comes from (BVM04h kinds) |
| --- | --- | --- | --- |
| `config` | bad option, value, pin, bus, address, or a double claim | not_sent | `usage`, `bad_arguments`, `bad_number`, `out_of_range`, `bad_hex` |
| `unsupported_board` | unknown board, missing feature, outputs not held | not_sent | `unknown_capability` |
| `rule_too_large` | jump range, module size, locals | not_sent | `branch_out_of_range`, `too_many_words`, `module_too_large` |
| `busy` | a rule occupies the board | not_sent | new |
| `closed` | use after `close()` or after a link error | not_sent | the client's own |
| `board_refused` | the board answered a run with an error. NACK, timeout and bad pin cannot be told apart until D6; the failing step is attached | unknown | `board` |
| `board_feature_disagreement` | the board refused at upload what its own `HELLO_ACK` promised: a tooling fault, not the user's | not_sent | `board` |
| `wrong_chip`, `calibration` | chip id or calibration block | unknown | driver |
| `not_ready` | a bounded poll gave up, or "no measurement" | unknown | driver |
| `out_of_range` | a converted value outside the part's range; raw bytes attached | unknown | driver |
| `config_lost` | the part's configuration no longer matches | unknown | driver |
| `malformed_reading` | wrong type or length | unknown | driver |
| `link` | cannot connect, timeout, closed, bad frame | unknown | `connect`, `transport`, `protocol` |
| `board_reset` | see below | unknown | new |

Assembly errors only the library's builder can cause (`unknown_op`,
`bad_label`, `invalid_module` and the like) are defects and surface as
`internal`.

- After `board_refused` the library resets the VM before the next operation.
- After `link`, every handle on that board is `closed`; reopening reads chip
  ids and calibration again.
- **Unplugged** is not a kind: the library reports what failed, not a physical
  cause (BVM18).
- **Silent reset.** A board can reset without the host's port failing (for
  example behind a USB bridge). Two checks work today: a `RUN` of a cached
  module answered "invalid program" with no offset means the slot is gone; and
  once per tick the scheduler reads `time.now_ms` and raises `board_reset` when
  board time advanced by less than host time, beyond a stated tolerance
  (modulo the clock's wrap). Both are detections, not proofs. Open question 4
  is the proper fix.

## 6. Fakes and the virtual board

### One implementation

```text
 Python / Ruby / Elixir tests          Lua / AWK tests
        │ native extension                  │ board-vm-session, sim://
        ▼                                   ▼
                  board-vm-virtual           (host; ships inside the extensions)
     board-vm-device + board-vm-runtime      the firmware's own code
     UnoR4Board<B> / Esp32Board<B> / PicoBoard<B>   the firmware's HAL adapters
              B = a backend over FakeBus
              board-vm-fake-peripherals      (no_std) FakeBus, parts, fault plans
```

`board-vm-fake-peripherals` is **BVM24's crate**, not a second one. `FakeBus`
exposes its own narrow bus trait (I²C write, read and transfer, ADC sample, PWM
duty, GPIO level) over BVM24's `I2cTarget`, so it needs nothing from BVM22. A
thin adapter implements each port's existing `*Backend` trait over it; that is
the only place HAL types appear. Parts: `Bme280`, `Lsm6dsox`, `Button` (seeded
bounce), `Led` (history), `AnalogSource`, and a **scripted part** (a register
map with reset values, or an expected-transaction → reply script). Every part
takes a `FaultPlan`; a fault may be chosen by transaction index, or by address
and register. No firmware image links these crates.

`board-vm-virtual` is the only virtual board: it takes the Elixir NIF's virtual
board out of that crate (the old `SimHal` is deleted), `sim://` uses it, so
values come back, and Python and Ruby extensions expose it as a transport with
`transact(frame)`. Because it is the same runtime, it follows the firmware's
release rules; item F2 therefore needs BVM22 step 1, so that the fake releases
by BVM22's table and not by today's accident.

### It must not be kinder than a real board

- The profile is the board's real adapter and limits: features, pins, buses,
  frame and program size, handles.
- Error mapping: the function that turns a `Wire` failure into a `HalError`
  moves into `board-vm-uno-r4`, and both the firmware and the fake backend call
  it. Under `uno-r4-wifi` a NACK is `UnsupportedMode`.
- A stuck bus gives **no response** under that profile (the real `Wire` has no
  timeout), so the client sees `link`, until a port timeout lands with D6.
- H1 records hardware bus transcripts and replays them into the fakes.

### One timebase

The virtual board takes the same injected clock as the host scheduler: a host
sleep and an on-board `sleep_ms` advance one virtual time. `sim://` and AWK's
`bvm_tick` (paced inside the session program) use it too.

### Scenarios

Text passed in as a string (the library reads no file). Unknown words and keys
are refused; the same scenario and seed give the same bytes.

```text
board uno-r4-wifi
i2c 1 0x76 bme280   seed=7 temperature_centi_c=2900..3100
i2c 1 0x6a lsm6dsox seed=11
i2c 1 0x18 script   reg.0x07=0400 reg.0x05=c191
gpio 2 button press_at_ms=100,900 bounce_us=500
adc A0 ramp 0..65535 step=256
fault i2c 1 0x76 nack register=0xF7 at=5 count=1
```

### Faults from both sides

| From above (user code) | Expected |
| --- | --- |
| Misspelled option; `period=` for `period_ms=` | `config`, lists valid names; nothing sent |
| `above_c=3000` | `config`: outside the part's range |
| Bus 7, address 0x80, reserved pin, pin 13 with the SPI bus claimed, one handle claimed twice | `config`; nothing sent |
| `read` before `open`, after `close` | `closed` |
| Sensor on an ESP32 | `unsupported_board` naming `i2c`; nothing sent |

| From below | Expected, then recovery |
| --- | --- |
| No device; NACK once at tick `k` | `board_refused`; earlier readings delivered; actuators driven safe; reopen, reads match |
| BMP280, 0x00 or 0xFF chip id | `wrong_chip` |
| Blank calibration | `calibration`; no division by zero |
| `measuring` never clears | `not_ready` after exactly the bound |
| Out-of-range raw values; "no measurement" code | `out_of_range`; `not_ready`; next sample normal |
| LSM6DSOX power-cycled | `config_lost`; reopen works |
| Stuck bus | `link`, then `closed`; clear and reconnect |
| Dropped, corrupted or late frame; board gone | `link`; `effect: unknown` |
| Board reset between ticks, port still open | `board_reset` |
| Seeded random bytes, many cases | the oracle's values or a typed error; no crash |
| A second error during close | original error reported, close error attached |

Link faults use **one** shared fault-injecting transport, promoted from the
`FaultyTransport` tests on branch `claude/board-vm-transport-faults`, not one
per language.

## 7. Capabilities

Each driver declares `requirements()`, for example `features: [i2c, time]`.
The check is one Rust function used by every client: the needed bits are a
subset of the `HELLO_ACK` set (BVM22), pins and buses come from BVM22's host
tables, and constant pins are proven (never the computed-pin opt-in). The board
still checks at upload.

Repository capabilities (CLAUDE.md rules 17–20): the driver and fake crates
declare none. Each language package has a `required_capabilities.json`, `BUILD`
and `BUILD_windows`; transport, clock and sleeper are injected; no test patches
a module.

Session protocol additions for Lua and AWK: a `push_bytes:<hex>` word; the
bytecode offset on error lines; a trace option that echoes each module's CRC;
`i2c <bus> <addr> write <hex> read <n> [poll <reg> <mask> <want> <tries>]`;
verbs `device`, `read`, `set`, `system`, `tick`, `deploy` that run the Rust
drivers inside the session program; and `sim` verbs refused on other endpoints.
Python, Ruby and Elixir bind `board-vm-drivers` in their native extensions and
use their own transports.

## 8. Testing bar

Every package: line coverage at least **95%**, enforced by its own `BUILD` (no
new CI job); README; `CHANGELOG.d/`; literate comments; every example in a
README or this spec run against the virtual board; both fault tables of §6.

| Package | Unit and property (seeded) | Coverage tool |
| --- | --- | --- |
| Rust crates | known answers; any bytes to any driver state gives a typed result; built modules always validate | llvm-cov scoped to the crate |
| Python | unittest | coverage.py |
| Ruby | minitest | SimpleCov |
| Elixir | ExUnit, plus crash and restart | `mix test --cover`, threshold 95 |
| Lua | busted | luacov |
| AWK | `tests/run.sh` | `tests/instrument.awk` (line coverage, stated) |

**API contract fixture.** `code/fixtures/board-vm/devices/api.json` lists, as
data, every device's option names and ranges, channels, kinds, operator names
and error kinds. Each package tests its public surface against it. It lands
before the first language package.

**Conformance transcripts** cover what the language user sees, not only the
wire: constructor options → modules sent; fault scenario → error kind and
fields; operator input → output vectors; readings and derived values. Lua and
AWK observe modules through the CRC trace. Known answers come from sources
independent of the fake: the data sheet's worked example, `oracle.py`, and
hardware captures. One command regenerates them. Negative controls: a changed
calibration byte, a dropped transaction and a reordered one must fail.

**User drivers.** Each language ships one worked driver for an MCP9808-class
temperature sensor, written only on the bus layer and tested against the
scripted part, to the same transcripts. It is the tutorial for writing one.

## 9. Work breakdown

A plan in dependency order, one pull request each; live status belongs in
GitHub issues. "Done" always includes §8's bar for the code touched. "BVM22
1–3" are its migration steps: language packages wait for them, because step 3
rewrites the same clients and deletes what they would otherwise have used.

| # | Item | Needs | Done when |
| --- | --- | --- | --- |
| H0 | Chip-id read on the Uno R4 by `upload .. hex` | board; a sensor for the positive case | The id, or the missing-device error, recorded as evidence |
| K1 | API contract fixture | — | Fixture and its schema checked in |
| F1 | Fake peripherals: `FakeBus`, parts, scripted part, `FaultPlan` | — | Register-level tests; seeds repeat; each fault fires and clears |
| D1 | Drivers: transaction builder, grants, `bme280`, `lsm6dsox` (parallel with F1) | K1, BVM22 2 | Known answers pass; sensor failures typed |
| D2a | `button`, `led` | D1 | Unit and fault tests |
| D2b | `analog` | D1 | Unit and fault tests |
| D2c | Rule compiler and `deploy` modes | D2a, D2b | Each V1 rule builds and validates; oversize and unsupported rules refused |
| F2 | Virtual board: backend adapters, scenario parser, `sim://`, Elixir NIF | F1, BVM22 1 | Elixir tests keep their meaning; values return; old `SimHal` gone; error mapping shared with firmware; stuck bus is silent; D1's transcripts and each V1 rule run end to end |
| DOC1 | Update BVM04h, BVM04, BVM18 for this design | — | Specs agree before code |
| F3 | Session: `push_bytes`, offset, CRC trace, `i2c` verb | DOC1, F2, BVM22 3 | A transfer runs from AWK and Lua against `sim://` |
| PT1 | Pico I²C, ADC, PWM ports (parallel) | F2, BVM22 3 | BVM14 qualification |
| PT2 | ESP32 I²C, ADC, PWM ports (parallel) | F2, BVM22 3 | BVM14 qualification |
| S1 | Session device, system and deploy verbs | F3, D1, D2c | Each verb and error kind over the line protocol |
| Z1 | Fuzz the scenario parser and session verbs | F2, S1 | No crash; bounded memory and time |
| P1a | Python: bus handles, devices, user driver | BVM22 1–3, F2, D1, D2b, K1 | Contract and transcripts pass |
| P1b | Python: scheduler, operators, failure policy | P1a | Both fault tables |
| P1c | Python: rules and examples (§2, logger, threshold alarm, IMU-driven LED) | P1b, D2c | Examples run in tests |
| N1 | Native packaging (wheels, gems, precompiled NIF) | P1a | A clean-machine install runs an example |
| R1 | Ruby package and examples | P1c | As P1a–c |
| E1 | Elixir package and examples | P1c | Plus restart with backoff and intensity |
| L1 | Lua package and examples | S1, P1c | As P1a–c |
| A1 | AWK library and examples | S1, P1c | As P1a–c; `tests/lint.awk` clean |
| T1 | Tutorials and wiring docs | P1c | A new user can wire and run §2 from them |
| H1 | Hardware runs: readings, the NACK path, latency per transport, bus transcripts | sensors (#24177) | Evidence recorded; differences fixed in the fakes |

Not scheduled until approved: session-held resources and the program cache
(their own BVM22/BVM03 change, then fakes, then devices; the multi-device
examples with actuators need the former), typed errors (D6), D1–D5, D7,
`pwm.write_us`, reset detection in firmware.

## Open questions for the owner

Each has a recommendation where there is one; none is decided.

1. **Drivers written once in Rust?** The alternative, five implementations,
   reads more like "built in high-level languages" and costs five copies of
   every formula and fix. Recommendation: Rust, provided the bus transaction is
   identical in all five languages, there is a scripted fake part, and each
   language has a worked driver of its own.
2. **BVM24 D6 first?** Typed bus errors, with the runtime error kind in the
   error payload and a real Uno bus timeout. Recommendation: yes; then D5
   before D1–D4.
3. **Servo.** Recommendation: out of V1; `pwm.write_us(pin, pulse_us,
   period_us)` as its own BVM02/BVM22 change, which depends on question 6.
4. **Reset detection.** Recommendation: yes; the board refuses `PROGRAM_BEGIN`
   and `RUN` until it has seen a `HELLO` since boot, with a distinct error.
5. **ESP32 and Pico bus ports?** Recommendation: yes, in parallel after F2.
6. **Held outputs.** Approve session-held resources (a)? Recommendation: yes;
   without it the composed examples do not work after BVM22.
7. **Program cache.** Approve several RAM slots (b)? Recommendation: yes,
   after measuring its RAM cost on the Uno R4.
8. **Actuator safety.** Are host-driven safe states enough, or should the board
   release outputs when the link goes quiet (a deadman)?
9. **Tethered sensing.** Is a system that stops when the host is unplugged
   acceptable as V1's headline?
10. **Lua: session or native?** `lua/board_vm_native` exists. Recommendation:
    the session program, sharing one path with AWK.
11. **Other clients.** Are TypeScript, Go, Java, C# and C rightly out of scope?
