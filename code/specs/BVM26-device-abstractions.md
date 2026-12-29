# BVM26 — Device abstractions: sensors, drivers and composed systems

**Status:** proposed design, 2026-12-28, revised after two reviews, and again
when the API fixture (K1) showed what was left unsaid: the state shape, the
operator contract, PWM LEDs, the error names and §10. Docs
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
approved**). Both links resolve once those branches merge. Also on BVM27
(live control: chunked upload with atomic replace, `STOP` at budget check
points, background runs on every port). BVM27 is written (branch
`claude/bvm-spec-amend`); this document was brought into line with it and
with the BVM01 and BVM04h amendments it makes, which are on this branch.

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
language, so that they feel native there, as thin layers over that one
implementation. This is the rule the clients already follow: their READMEs
say that framing, bytecode and validation live in Rust and the language is
sugar over it.

**This is decided, not recommended.** The owner, 2026-12-28: "We should
definitely do one implementation for sensors and then expose it via idiomatic
implementations in each language." [§1](#1-layers) states what follows from
it.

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
  configured on `Wire`, so its default applies (below).
- The fakes: `board-vm-loopback` (behind `sim://`) runs GPIO and time and
  returns no values. A second `SimHal` lives inside the Elixir NIF crate.
  Ruby and Python tests script replies by hand (`fake_board.rb`,
  `pty_board.py`). None has an I²C bus.
- An upload of more than **248 bytes** fails on every serial port and on the
  TCP server, although boards advertise thousands: the client sends the module
  as one chunk and the board echoes it into a 256-byte reply (issue #24181).
  The loopback board accepts larger modules, and `sim://` did until F2c.
- `time_budget_ms` is on the wire and nothing reads it. A background run
  advances only in the Uno R4 SerialUSB server and the TCP server; on the Uno
  R4 UART server, the ESP32 and Pico firmware helpers and the bench loop it
  gets one slice and stalls, and the loopback board never advances it (issue
  #24182). Both issues are pinned by the tests in `board-vm-port-tests`
  (branch `claude/board-vm-stop-upload-repro`).
- `STORE_PROGRAM` writes to storage on the Uno R4, but **nothing runs a stored
  program**: the device has no `RUN_STORED` handler and no firmware loads one
  at boot.
- The board nonce is a constant in each firmware, so a host cannot tell from
  `HELLO` that a board has reset. BVM22 §3 relies on a changed nonce and has
  the same hole.

**A V1 gate for I²C on any real board.** The core's `Wire` waits for a
transfer against a 100 ms default (`WIRE_DEFAULT_TIMEOUT_US`, by `micros()`),
but no board has shown that a stuck bus comes back within it, or works again
afterwards, so a stuck bus is assumed to block the board until someone
power-cycles it. No I²C feature is used on,
or called supported for, a real board until its firmware has a **bounded bus
timeout or watchdog recovery** (item BT). This is separate from D6, which is
about telling errors apart, and needs no new instruction.

**So the sensor drivers in this spec will work on real hardware on the Uno R4
WiFi once BT lands, and are gated by BT today.** GPIO devices (button, LED) work on all three boards. I²C, ADC and
PWM on the ESP32 and Pico are port work (items PT1 and PT2).

## Decisions

| # | Question | Decision |
| --- | --- | --- |
| 1 | Where drivers live | **Decided by the owner, 2026-12-28.** One Rust crate, `board-vm-drivers`; languages must not copy register maps, compensation arithmetic or the transactions a driver sends ([§1](#1-layers)) |
| 2 | How a driver talks to a board | Sans-I/O: it returns the next bus transaction and is handed the result; each client's transport carries the module |
| 3 | User-written drivers | The same bus transaction is exposed in all five languages, with a scripted fake part to test against |
| 4 | Where conversion runs | On the host in V1; nothing in V1 needs an unapproved VM instruction |
| 5 | What runs on the board | Only a **rule** the user deploys explicitly |
| 6 | Authority | A device receives one sealed handle for one bus address or one pin, not the board |
| 7 | Capabilities | Feature bits from `HELLO_ACK` (BVM22) and BVM22's shared `admit`; no other source |
| 8 | Fakes | One Rust bus model; one virtual board running the firmware's dispatcher, interpreter and HAL adapters |
| 9 | Errors | One taxonomy; a cause the board cannot report is not guessed |
| 10 | Holding outputs and re-running programs | Session-held resources (a BVM22 change) and a RAM program cache (specified in BVM27), **pending owner approval** |
| 11 | What V1 promises | A sensors-only logger and an on-board rule; nothing promised needs held resources |

## Limits that shape the design

### Outputs are not held between transactions

`led.set(True)` then `env.read()` are two programs on the board. Today the LED
stays on **by accident**: `PROGRAM_BEGIN` resets the VM, but `gpio_close` is a
no-op on all three ports and PWM is never released. BVM22 step 1 (issue
#24175) fixes both: its
release table releases everything on `STOP`, `RESET_VM`, a change of program,
a reset-flagged `RUN` and a halt without keep, and a closed pin must return to
undriven. (Step 1 releases at `PROGRAM_BEGIN`; BVM27 moves that release to
the **commit** at `PROGRAM_END`, so a failed or abandoned upload disturbs
nothing. The rest of this document says "commit".) The read then turns the LED off. The Elixir `SimHal` already removes
a pin on close.

**Proposed, pending owner approval:**

- **(a) Session-held resources.** A resource class that survives
  a commit (a change of program) and a reset-flagged `RUN`. Only `STOP`, `RESET_VM`, a new
  session (`HELLO`) or a fault releases it, so a failed sensor read still turns
  outputs off. A new BVM22 feature bit, `held_resources`, says a board has it.
  The encoding belongs to a BVM22/BVM03 change. **A precondition for approving
  it with any actuator that can cause harm** (a motor, heater, valve, relay or
  lock) is a board-side release on link loss (open question 8).
- **(b) A RAM program cache.** Several program slots keyed by program id:
  upload once, then `RUN` by id, one exchange per operation. The CRC is not
  part of the key; it only detects disagreement (the board compares length
  and CRC at `PROGRAM_BEGIN` to answer "already loaded", and a CRC-32 match
  is not proof that two modules are the same). It overlaps BVM27's atomic
  replace, so it is specified there (BVM27 1.7).

#### One actuator, without (a)

Until (a) exists, V1 allows an actuator only on its own:

- An actuator's module runs with `keep_handles_after_run`. Without keep, the
  module's own halt releases the pin and the LED goes dark at once.
- While an actuator is open on a board that lacks `held_resources`, **any
  transaction on that board other than that actuator's own** is refused with
  `unsupported_board` ("outputs are not held") before anything is sent: another
  device's read or write, a rule, and the library's own clock check (`scan()`
  is refused as [`config`](#bus) whenever an actuator is claimed). So a `System` with an actuator and any other device is refused.
- The clock check (§5) is therefore **off** in a system that has an actuator. A
  silent reset is noticed when the next request is answered `NoSession`
  (`0x0007`: the board has seen no `HELLO` since it booted), or, for a slot
  that is gone for another reason, when the next `set` re-runs the cached
  module and is answered `ProgramNotLoaded` (`0x0218`). Both are
  `board_reset` (§5). Because `NoSession` answers an upload too, a `set` with
  a **changed** value notices the reset as well.
- Every `set` still passes the pin through undriven, because the run is
  reset-flagged. Re-running the same value takes microseconds; a **changed**
  value needs an upload, and its commit releases the pin until the new
  module runs, which is visible on a lamp. (b) does not remove this: a
  module with another constant is another program, and only (a) keeps an
  output across its commit (BVM27 1.7).

#### What an actuator's state means

`led.state` is never a bare value. It is one of three variants, and **every
variant** carries `confirmed_ms`, the host-clock time of the board answer that
established it, and `age_ms`, how long ago that was:

| State | Fields | `confirmed_ms` is the time of |
| --- | --- | --- |
| `driven` | `value`, `confirmed_ms`, `age_ms` | the answer to the `set` (or `open`) that drove the pin |
| `unknown` | `confirmed_ms`, `age_ms` | the last answer that said what the pin was: a drive the board did, or a release. `busy`, or an error answer whose `RESET_VM` failed, says nothing about the pin and does not move it |
| `not_driven` | `confirmed_ms`, `age_ms` | the answer that released the pin: the fault report, or the successful `RESET_VM` |

`not_driven` has no `value`: nothing is driven. `value` is a boolean, on or
off, for a GPIO and a PWM LED alike ([PWM LEDs](#pwm-leds)).

**Before the first `set`.** Construction is inert, so an actuator that has not
been opened has no state: reading `state` or `last_commanded` before `open()`
or after `close()` is the error `closed`, like any other use. `open()` runs
one module that opens the pin and **drives the safe state**, with keep. An
open output pin must be at some level, and undriven is not a safe state (§5),
so the declared safe state is the only level the library may choose by itself.
`open()` therefore returns what a `set` of the safe value returns,
`last_commanded` is the safe value, and from then on the rules below apply.
There is no state the board has not answered for.

**Opening must not glitch.** `gpio.open` makes the pin an output and
`gpio.write` sets its level, as two calls. A port that drives the pin low in
between turns an active-low load on for a moment. So every port must **latch
before direction**: `gpio.open` in output mode records the claim and leaves
the pin undriven, and the first `gpio.write` sets the output latch and only
then enables the driver. This needs no new instruction. It is part of the port
contract, the virtual board models it (the output history of an active-low
LED shows no on level before the first commanded one; items F1 and I1 test
it), and a port that has not been qualified for it is a second reason,
besides the link-loss release, to refuse `load="power"`.

The rule is about the **first drive of a pin**, whatever drives it:

| Latch before direction covers | How |
| --- | --- |
| `gpio.write` | the first write sets the output latch, then enables the driver |
| `pwm.write` | there is no `pwm.open`: `pwm.write` takes a pin number, and the pin is undriven until the first write. The first write loads the duty, then connects the timer to the pin. An active-low PWM LED is off at duty 65535, so a pin that started at duty 0 would flash at full brightness |
| `board-vm-eject` | native code ejected from a rule (§4) makes the same calls in the same order: the generated C sets the latch or the duty before the direction. An ejected rule that glitches where the interpreted one does not is a defect of the ejector |

AWK and Lua have no properties. In Lua, `led:state()` returns a table
`{ name, value, confirmed_ms, age_ms }` and `led:last_commanded()` a boolean.
When the LED is not open each **raises**, like every other call of the Lua
client: an error table whose `kind` is `closed`. There is no second
convention of returning `nil` and an error.
In AWK, `bvm_state("led")` returns the variant's name and sets
`bvm_field("led.state.value")`, `.confirmed_ms` and `.age_ms`, and
`bvm_field("led.last_commanded")`. **For `unknown` and `not_driven` it clears
`led.state.value`** (the empty string), so a value left by an earlier
`driven` is never read as the present one. When the LED is not open it
returns `""`, clears all four and sets `BVM_ERROR_KIND` to `closed`. Both use
the session verb `output_state`; the name keeps it apart from BVM01's
`READ_STATE`, which reads a VM's state and has nothing to do with a pin.

| Language | Actuator state |
| --- | --- |
| Lua | `led:state()`, `led:last_commanded()` |
| AWK | `bvm_state("led")`, `bvm_field("led.state.value")`, `bvm_field("led.last_commanded")` |

With the clock check off (always so for an actuator without (a)), nothing tells
the host that the board still holds the pin. So a successful `set` **returns**
`driven(value, confirmed_ms, age_ms)`, and every later read of `led.state` is
`unknown(confirmed_ms, age_ms)`. `led.last_commanded` is a separate, plainly
named value; it is what `skip_and_restore` re-drives, never evidence of the
pin. With the clock check on, `state` stays `driven`, its age growing, until a
check or an operation says otherwise. A silent reset can go unnoticed for up
to one `clock_check_ms` interval, so `driven` means no more than that.

**Link loss leaves outputs held.** A kept or held output stays driven when the
cable is pulled or the host dies, and V1 has nothing on the board that releases
it.

**An actuator declares its load class** when it is constructed:
`load="indicator"` (nothing is harmed if it stays on) or `load="power"` (a
motor, heater, valve, relay or lock). **No actuator has a default, `led`
included**: an LED pin can drive a relay, so an omitted `load` is `config`,
for a device and for a rule's output alike. A `power` load is refused
as `config` unless the board advertises a link-loss release, a further BVM22
feature bit (`link_loss_release`) that no board has today, **and** its port is
qualified to open an output without a glitch
([latch before direction](#what-an-actuators-state-means)). The class is the
user's statement: the library cannot tell an LED from a relay, so do not
declare `indicator` for a load that can cause harm.

#### PWM LEDs

`board.pin(9).pwm()` returns the sealed PWM handle, beside `.output()`,
`.input(pull)` and `.analog()`. The pin must be a PWM pin in the board's table
and the board must advertise `pwm`. No call sets the PWM frequency, so there
is no frequency option: the board's own is used.

`brightness_permille` is a **constructor option**, not a method and not an
argument of `set`. It is the brightness of "on", from `1` to `1000`; `0` is
refused, because on would equal off. It is **required on a PWM handle**
(construction names every option that changes a number) and `config` on a GPIO
handle. So every LED has one shape:

| | GPIO handle | PWM handle |
| --- | --- | --- |
| `set(true)` | the active level | duty `floor(brightness_permille × 65535 / 1000)` |
| `set(false)` | the inactive level | duty `0` |
| `active="low"` | levels swapped | the duty sent is `65535 − duty`, with the duty above |
| `state` value, `last_commanded` | boolean | boolean |
| `safe` | `off` or `on` | `off` (duty for off) or `on` (the declared brightness) |

The duty is computed on the host and sent as a constant, so nothing here needs
a new instruction. A board's PWM has fewer than 16 bits; its table gives the
number. A brightness whose duty would round to **zero steps** there
(`duty >> (16 − bits)` is 0) is `config`, not a dark LED that claims to be on.

`close()` writes the **off** duty before releasing a PWM pin (0 when active
high, 65535 when active low). The reason is the timer: on some ports it can
keep running after the pin is released, and a later claim of the pin would
inherit the old duty. Writing off first makes that leftover harmless. Whatever
`close()` wrote, the pin ends **undriven**: off is a level on the way out, not
the final state.

A brightness changed from the host while the program runs is **not in V1**:
every changed duty is a fresh upload, and the pin passes through undriven on
the way, which is visible on a lamp. To change it, close the LED and construct
another. On the board, the `follow` rule (§3) passes an ADC sample to the
duty. Whether the host should set a duty at run time is open question 14; it
does not decide the servo question (3), and nothing here depends on
`pwm.write_us`.

**`safe`** is required, has no default, and is `off` or `on`. It is the level
the library **drives while the device is open** and something has gone wrong
or is ending: at `open()`, when a system stops, under `skip_and_safe`. It is
not BVM22's safe state. That one is *undriven*, and it is what every release
gives: a close, a fault, a `RESET_VM`. So `safe` can never promise more than
"while the board and the link are both working".

`safe="on"` is therefore allowed **only with `load="indicator"`** (a lamp
that should stay lit while the program is alive). With `load="power"` it is
`config`: a load that can cause harm must not be one whose chosen fallback is
energised, when every release then drops it anyway. This is a proposal (open
question 16).

#### After a fault

A fault releases everything on the board, held or kept, and so does the
`RESET_VM` the library sends after `board_refused`. The object must not go on
believing its LED is on. After either, the library marks every actuator on that
board **not driven** (`led.state` is `not_driven(confirmed_ms, age_ms)`, not the
last value; the time is that of the fault report or of the `RESET_VM`
answer), and:

| `on_error` (system with an actuator) | Then |
| --- | --- |
| `stop` | drive each safe state, report, stop |
| `skip_and_restore` | re-drive the last commanded value, report it in `tick.outputs`, continue |
| `skip_and_safe` | drive the safe state, report it in `tick.outputs`, continue |

Plain `skip` with an actuator is `config`: it does not say what the output
should do. An actuator used outside a `System` is only marked not driven;
nothing is re-driven behind the user's back.

Rejected: re-writing the pin inside every other module (it glitches the pin and
hides the problem); putting the whole system on the board (needs BVM24 D5 and
on-board conversion).

### Uploads are capped by the frame size

Until BVM27's chunked upload, the builder's limit is the **effective** upload
cap: the smaller of the board's advertised `max_program_bytes` and its
advertised `max_frame_payload` less 8 bytes of echo overhead (program id 2,
offset 4, length 2). Today's ports advertise a payload of 256, so the cap is
**248**; a port with another frame size gets its own. A larger module is
`rule_too_large` before anything is sent. A port test checks that the
advertised payload is the reply buffer the firmware really has. Every module V1 can
generate has its size asserted against that cap in tests. Estimates, to be
replaced by those measurements: a BME280 read with its poll about 120 bytes, an
LSM6DSOX read (three checks and a read) about 120, a rule about 100 to 150.

### Each operation costs round trips

| Operation | Exchanges |
| --- | --- |
| One transaction (`PROGRAM_BEGIN`, chunk, `PROGRAM_END`, `RUN`) | 4 |
| Re-`RUN` of the module already in the slot (works today) | 1 |
| BME280 `open()` | 12–18 |
| §2's logger, per tick with both sensors due (two reads) | 8 |
| The same on a tick with the clock check (§5) | 12 |
| The two, with (b) | 2, or 3 |

The executor re-runs by id when the slot already holds the identical module
(it remembers the CRC, and forgets it after any error or deploy). `plan()`
reports exchanges per operation, and the scheduler reports missed slots rather
than pretending to keep a period it cannot.

No latency has been measured. By byte count only, under today's echoing
protocol (the board sends each upload request back), with turnaround and board
time excluded: at 115,200 baud (11,520 bytes a second) an IMU-driven LED
update, one read and one write, moves about 590 wire bytes, so it is **at most
about 19 a second**; a §2 tick with both sensors moves about 800, so at most
about 14 (about 975 and 11 on a tick with the clock check). These are upper bounds. Item H1 measures them per
transport, and BVM27 changes the byte counts.

## 1. Layers

**One implementation.** The four floors of [the idea](#the-idea) are a rule,
decided by the owner on 2026-12-28:

- **Floors 1 and 2, the bus and the drivers, are written once, in Rust**
  (`board-vm-drivers`): each part's register map, its arithmetic, the
  transactions it sends, and the typing of its faults.
- **Floors 3 and 4, device objects and composition, are written in each
  language**, idiomatically, as thin layers over that one implementation.
- **No language package may re-implement a driver's register map, its
  arithmetic or the transaction it sends.** A register address, a scale
  factor or a compensation formula in a language package is a defect, however
  small.
- A language reaches the Rust drivers in one of two ways, drawn in
  [§6](#one-implementation): Python, Ruby and Elixir through their native
  extension; Lua and AWK through `board-vm-session`. There is no third.
- **A user's own driver is the only driver code written in a language**
  ([Bus](#bus), and the worked MCP9808-class example of §8). It is written
  against the same Rust transaction builder, through `transact` or the
  session's `i2c` verb: it chooses the steps, and Rust builds, checks and
  sends the module. So the bus layer is still single, even there.

[§8](#8-testing-bar) says how each package proves it.

### Handles: authority is per part

```text
board.i2c(1).device(0x76)          one address on one bus
board.pin(13).output()             one pin, one mode
board.pin(2).input(pull="up")
board.pin("A0").analog()
board.pin(9).pwm()
```

| Argument | Accepted | Otherwise |
| --- | --- | --- |
| `bus` | an integer `0`..`255` that the board's table lists as an I²C bus | `config` |
| `address` | `0x08`..`0x77` (8..119), the 7-bit addresses the I²C specification does not reserve, which is also what `scan()` probes. No 10-bit addresses | `config` |
| `pin` | an integer `0`..`255`, or a name from the board's table such as `"A0"`; it must be in the table, not reserved, and able to do what the handle asks | `config` |
| `pull` | `"up"`, `"down"` or `"none"`: the three input modes `gpio.open` has. **Required**, no default | `config`; a board whose HAL lacks that mode refuses the upload |

The numeric bounds are the widest any board can have (the call takes the
value in one byte). The board's table always narrows them: on the Uno R4 WiFi
bus 7 is refused because the table has no bus 7.

Each call returns a sealed handle that can be claimed **once**. A device
accepts only handles, never the board (CLAUDE.md rules 16 and 18). The
executor, in Rust, checks every transaction a driver asks for against the
grant (bus, address, pins) before building a module. In a dynamic language a
seal stops mistakes; it is not a sandbox.

Claims go through BVM18's resource plan (built in item D1), which also covers
bus routes: on the Uno R4 WiFi, A4/A5 are I²C bus 0, so a plan that claims
bus 0 and A4 as an analog input is refused. Every generated module then passes
BVM22's shared `admit` (`Interactive`; `Shipping` for a stored or ejected rule). The
board profile is resolved from `HELLO_ACK` and the host table for that board
id; it is not passed in separately.

### Bus

The one I²C primitive is a **transaction**, the same in all five languages:

```text
BusTransaction = { steps: [write(bytes) | sleep_ms(n) | poll(reg, mask, want, tries)]
                   result: none | read(write_bytes, n) | level | sample }
```

A user's driver runs one with **`transact`**, a method of the I²C device
handle and the only one it has: `device.transact(steps, result)`. In AWK and
Lua's session it is the `i2c` verb of §7. It returns nothing for `none` and
exactly `n` bytes for `read`. `level` (0 or 1) and `sample` (0..65535) are the
results of GPIO and ADC handles; the built-in drivers use them, and V1 gives a
user's driver no `transact` on a pin.

| Part | Range | Why |
| --- | --- | --- |
| `write` `bytes` | `1`..`32` bytes | a `bytes` value holds at most 32 |
| `sleep_ms` `ms` | `1`..`65535` | `time.sleep_ms` takes a `u16` |
| `poll` `reg` | `0`..`255` | one register byte |
| `poll` `mask` | `1`..`255` | a mask of 0 matches anything |
| `poll` `want` | `0`..`255`, and no bit outside the mask | otherwise it can never match |
| `poll` `tries` | `1`..`100` | bounded, and small enough to count in the module |
| `read` `write_bytes` | `0`..`32` bytes | empty means a plain read |
| `read` `n` | `1`..`32` | as `write` |

A value outside its range is `config`. `poll` reads `reg`, and succeeds when
`value & mask == want`; otherwise it sleeps **1 ms** and tries again, `tries`
reads in all. For the timing rule below, the builder plans
**30 ms for each I²C transfer** (one write, one read, or one write-then-read)
and 1 ms for each GPIO, ADC or PWM call, so one try of a `poll` counts 31 ms.
The 30 ms is a proposal: it is the 25 ms bus timeout proposed for item BT's
firmware, per transfer, plus 5 ms for the call around it. Neither figure is
set until the owner answers open question 15.

It compiles to one BVM1 module: open the bus, run the steps, `return_top`, run
with the reset flag (there is no `i2c.close` call). `n` is at most 32; the
module's size is at most the [effective upload cap](#uploads-are-capped-by-the-frame-size); a loop body over 127 bytes
is refused with `rule_too_large`. `poll` uses only today's instructions;
when it gives up, the module returns a `u8` instead of the `bytes` result. The
builder records which step each faulting offset belongs to, so an error says
"reading register 0xD0 at 0x76 on bus 1".

**No transaction outlasts the link timeout by surprise.** Before sending, the
builder computes every transaction's worst-case duration: its `sleep_ms` steps,
each `poll`'s `tries` times a stated per-try bound, and a stated bound for each
other bus operation. If that exceeds the link timeout, the timeout is raised
for that `RUN`, to at most 60,000 ms, and restored on every exit path: success,
a board error, a link error, an exception or an interrupt. A longer
transaction, or one the transport cannot be set high enough for, is refused as
`config` and nothing is sent.

`board.i2c(1).scan()` probes addresses 0x08–0x77, one transaction each, because
an absent device faults the program. It is slow (112 transactions), needs the
whole bus, and until D6 can only report "answered" or "did not". Each failed
probe is a fault, which releases outputs, so `scan()` is refused as `config`
while any actuator on the board is claimed, whether or not the board holds
resources.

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
| `lsm6dsox` | accelerometer, gyroscope, temperature | Sets block data update and address auto-increment. In one module: check the configuration registers it wrote (`CTRL1_XL`, `CTRL2_G`, `CTRL3_C`, each a `poll` with one try, giving `config_lost`), then read 16 bytes from 0x1E: `STATUS_REG`, the reserved 0x1F, and 0x20–0x2D (temperature, gyroscope, acceleration). The host requires `XLDA` (bit 0) and `GDA` (bit 1) of the status byte, else `not_ready`: with block data update on, a read faster than `rate_hz` returns `not_ready`, never a repeated sample. Reading through the reserved 0x1F is **[N]**: not confirmed on hardware until H1. 0x1A–0x1D are **not read**: they are interrupt-source registers, and this spec has not confirmed in the data sheet that reading them has no clear-on-read effect |
| `button` | switch on a GPIO | Polarity and pull required. **A polled button misses a press shorter than the poll period** |
| `led` | LED on a GPIO or PWM pin | Polarity, `safe` and `load` required; `brightness_permille` required on a PWM handle and refused on a GPIO one ([PWM LEDs](#pwm-leds)) |
| `analog` | divider on an ADC pin | `reference_mv` required unless the board table gives it |

Registers, scale factors and timing are checked against the recorded data
sheet revision when each driver is written. The independent oracle for the
compensation arithmetic is BVM24's `oracle.py` (which uses no Board VM code),
anchored on the BMP280 data sheet's worked example and cross-checked against
the data sheet's floating-point formulas. The worked example anchors
temperature and pressure only; humidity rests on the floating-point
cross-check.

### Device, reading and kinds

A device is one driver, one handle and its options.

- Construction names every option that changes a number. An unknown name is an
  error that lists the known ones. There is no default address.
- Units are in names (`period_ms`, `above_c`, `reference_mv`). A value outside
  its range is refused, not clamped. An integer option takes an integer: a
  boolean, a string, or a number with a fraction part is `config`, and so is
  a float that happens to be whole where the language can tell (`2.0`). In
  AWK the text must match `-?[0-9]+`.
- Construction is inert; `open()` reads the chip id and calibration.
- Clock and sleeper are injected, as **one object**: the `clock` has two
  operations, `now_ms()` and `sleep_ms(n)`. They are one object so that a fake
  clock's sleep advances the time it reports (§6, one timebase). There is no
  default clock. A `System` takes it as its required `clock` option; a device
  used outside a `System` uses the clock its board was opened with.

A **Reading** is uniform: `channel -> (integer, unit, scale)`, for example
`temperature -> (2345, "degC", 100)`, plus `requested_ms` and `received_ms`
from the injected host clock, and the raw bytes. The value is
`integer / scale`. Every integer fits in a signed 32-bit word, so it is exact
in a Lua or AWK number. **A channel name has one unit and one scale
everywhere**, whichever part reports it; that is what lets a kind be swapped.

Times from the host clock (`now_ms()`, `requested_ms`, `received_ms`,
`scheduled_ms`, `confirmed_ms`) are **non-negative integers up to 2^53 − 1**,
the largest every one of the five languages holds exactly. A clock that
returns anything else (negative, a fraction, a larger number, a time earlier
than its last) is `config`. `age_ms` is a difference of two of them.
`clock.sleep_ms(n)` is asked for 0 to 86,400,000 ms.

**Floor division.** Every division in this spec rounds toward minus infinity.
That is not what every language's `/` does, so each package uses one named
helper and nothing else:

| Language | Floor division |
| --- | --- |
| Python | `a // b` |
| Ruby | `a.div(b)` |
| Elixir | `Integer.floor_div(a, b)` |
| Lua | `a // b` |
| AWK | `bvm_floor_div(a, b)` |

Elixir's `div/2` truncates, so it is not the helper. Lua's `//` is why the
Lua package needs **Lua 5.3 or later**. AWK needs a function because `int()`
truncates. The shared operator vectors must include negative sums that do not
divide evenly (−7 over 2 is −4), or a truncating implementation would pass.

| On a Reading | Gives |
| --- | --- |
| `channels` | the channel names, in the order of the table in §10 |
| `value(channel)`, `unit(channel)`, `scale(channel)` | the three parts; an unknown channel is `config` |
| `raw` | the bytes the board returned for this reading, unchanged: the data block of an I²C part, one byte (0 or 1) for a level, two bytes, high byte first, for an ADC sample |
| `requested_ms`, `received_ms` | host clock, before the first exchange and after the last |
| `<channel><suffix>`, such as `temperature_c` or `accel_z_g` | sugar: `integer / scale` as the language's number. The suffix is the unit's, from the table below. A `bool` channel has no suffix and gives a boolean (`pressed`) |

Each language spells these its own way (a method, a function taking the
reading, a field). AWK has no objects: `bvm_field("env.temperature")` is the
integer, `bvm_field("env.temperature.scale")` and `.unit` the other two, and
`bvm_field("env.raw")` the bytes in hex; it does the division itself, as §2
shows.

| Unit | Suffix | Meaning |
| --- | --- | --- |
| `degC` | `_c` | degrees Celsius |
| `Pa` | `_pa` | pascals |
| `percentRH` | `_rh` | percent relative humidity |
| `g` | `_g` | standard gravity |
| `dps` | `_dps` | degrees per second |
| `mV` | `_mv` | millivolts |
| `raw` | `_raw` | a raw code; ADC samples are scaled to 16 bits |
| `bool` | none | 0 (false) or 1 (true) |

The channels, their scales and how each integer is derived are in
[§10](#10-channels-and-options).

**Kind interfaces** let a part be swapped without changing a pipeline:

| Kind | Channels |
| --- | --- |
| `Thermometer` | `temperature` |
| `Accelerometer` | `accel_x`, `accel_y`, `accel_z` |
| `Switch` | `pressed` |

`bme280` is a `Thermometer`, `lsm6dsox` an `Accelerometer`, `button` a
`Switch`. **`lsm6dsox` is not a `Thermometer`**: its temperature is the die's,
with an offset of up to ±15 °C in the data sheet, so it is reported as
`die_temperature` and cannot stand in for an air temperature by accident.

### Composition

The core is a **tick scheduler**, which also works in AWK:

```text
system.schedule({ name: period_ms, ... }, count) -> tick, tick, ...
tick = { number, scheduled_ms,
         readings: name -> Reading,   only the devices due at this tick
         errors:   name -> error,     under a skip policy
         outputs:  name -> state,     actuators re-driven or made safe
         missed:   [names] }          slots that passed unread
system.every(period_ms, [names], count)   = the schedule with one period
```

A tick is yielded whenever **any** device is due and carries only what was
read. All periods start together; devices due together are read one at a time,
in the order they were added. A slot that has already passed is listed in the
next tick's `missed`; there is no catch-up burst. `count` counts ticks and may
be an explicit "forever".

| | Rule |
| --- | --- |
| `period_ms` | `1`..`86400000` (one day). A period the link cannot keep is not refused; it shows up as `missed` |
| `count` | `1`..`2147483647`, or forever. **Required**: an omitted, zero or negative count is `config`, never forever |
| forever | Python `count="forever"`, Ruby `count: :forever`, Elixir `count: :forever`, Lua `count = "forever"`, AWK `bvm_tick(periods, "forever")` |
| names | each must be a **sensor** added to this system, and there must be at least one; anything else is `config`. A device that is added but not scheduled is simply not read |
| actuators | **cannot be scheduled**: an actuator has no `read`, so its name in a schedule is `config`. It is driven by `set`, and appears in `tick.outputs` only when the failure policy re-drove it or made it safe |
| `tick.number` | `1`..`2147483647`: starts at 1 and goes up by one for each tick yielded, so the last tick of a counted schedule has `number == count`. A forever schedule that reaches the last number (24.8 days at 1 ms) yields that tick, then stops through the ordinary close path and raises `schedule_exhausted`: it does not wrap or repeat a number, and it does not end as if it had been counted |
| `tick.scheduled_ms` | the slot's time on the host clock: the start plus a whole number of periods, not the time the read happened. The first slot is the start itself, so tick 1 carries every scheduled device |

The host puts **no wall-clock limit** on a forever schedule. The user stops it:
`break` or `s.stop()` from the loop, or the language's interrupt or shutdown
(Ctrl-C, stopping the Elixir process). Each of those runs the ordinary close
path, safe states included. For AWK, the session program does the same when its
input ends. A killed process runs nothing, and outputs stay held.

Operators are small state machines with one method, `push(input) -> output or
nothing`, so the same names work inside any loop; languages may add stream
forms as sugar. Their vectors live in `code/fixtures/board-vm/devices/`.

**Every operator has exactly one input**, and the table says what it is. The
two that combine devices take a **tick**, which already holds the readings of
several devices, and are built with the two device names to look for. There is
no second `push`.

| Operator | Meaning |
| --- | --- |
| `map(f)` | convert or pick a channel |
| `moving_average(channel, n)` | mean of the last `n`, rounded toward minus infinity; nothing until it has `n` |
| `threshold(channel, above_c, below_c)` | boolean with hysteresis; the bound's name carries the unit (`above_g`, `above_mv`) |
| `changes()` | pass a value only when it differs from the previous one |
| `zip(a, b)` / `latest(a, b)` | pair values tick by tick, or by the newest of each |

| Operator | Input | Output | Details |
| --- | --- | --- | --- |
| `map` | anything | `f(input)`; nothing when `f` returns nothing | `f` is a function of the language. **AWK has no `map`**: it cannot pass a function, and does the arithmetic in its loop |
| `moving_average` | a Reading with `channel` | a Reading with that one channel, same unit and scale, and the times and raw bytes of the newest input | `n` is 1..64. The sum of 64 values fits a Lua or AWK number exactly. A Reading without the channel is `config` |
| `threshold` | a Reading with `channel` | a boolean, on every push | see below |
| `changes` | anything | the input, when it differs from the last input pushed; the first input always passes | Readings are compared by their channels' integers, not by their times or raw bytes |
| `zip` | a tick | the pair (reading of `a`, reading of `b`) when **this tick** carries both; otherwise nothing | holds no state, so it cannot grow |
| `latest` | a tick | the pair of the newest reading of each, on every tick that carries `a` or `b`, once both have been seen; otherwise nothing | holds one reading of each |

For `zip` and `latest`, `a` and `b` are device names and must differ. A
reading that failed is not in `tick.readings`, so it is never paired.

**`threshold`.** The bounds are named `above_<suffix>` and `below_<suffix>`
with the suffix of the channel's unit ([Device, reading and
kinds](#device-reading-and-kinds)); both are required, and a suffix that is
not the channel's is `config`. The comparison is **strict**: the output
becomes true when the value is greater than `above`, becomes false when it is
less than `below`, and otherwise stays as it was. It starts **false**. `below`
must not exceed `above`. Each bound must lie inside the channel's range in
§10, so `above_c=3000` is `config` when it is built. A channel that §10 does
not list (a user driver's own) and a `bool` channel cannot be thresholded in
V1: with no declared scale and range there is nothing to check a bound
against, so it is `config`. A user's driver that reports a §10 channel with
its unit and scale, as a `Thermometer` does, works. A pushed Reading whose
channel has another unit or scale is `config`.

Re-reading a failed device is a device option, not an operator:
`add(name, device, retry={count, backoff_ms})`. The time it takes counts
against the schedule. `count` is the number of **re-reads**, 1 to 5 (for
none, leave `retry` out). `backoff_ms` is 0 to 9,999, the same pause before
each re-read: below the total, because a re-read takes time too. The
worst-case total (every backoff and every
[transaction](#bus)) is at most 10,000 ms; more is `config`. Only an error a
second read can cure is retried: `board_refused`, `not_ready`,
`malformed_reading` and `reading_out_of_range` (open question 19). Every
other kind ends the read at once. `retry` on an actuator is `config`.

A retried read must be **idempotent**: running it twice must leave the part
as running it once would. That **includes a re-run after a partial read**: the
failed attempt may have stopped after any of its steps, so the read must be
safe to start again from each of them, not only after a complete one. The built-in sensors' reads are (a forced
measurement, or a plain register read with nothing that clears on read). A
user's driver is retried only if it declares its read idempotent; otherwise
`retry` on it is `config`. The declaration is a property of the driver named
**`idempotent`**. It has no default that helps: a driver that does not say
`true` is not retried.

| Language | Idempotent read |
| --- | --- |
| Python | `idempotent = True` |
| Ruby | `def idempotent? = true` |
| Elixir | `def idempotent?, do: true` |
| Lua | `idempotent = true` |

These are a class attribute, a method, a callback and a field of the driver
table.

- **Only the boolean `true` declares it.** The boolean `false`, or no
  declaration, means not retried. **An absent field is undeclared**, and in
  Lua that includes a field set to `nil`, which Lua cannot tell from one that
  was never set. **Any other value is `config`** when the device is added,
  with or without `retry`: the string `"false"`, the number `0` and (outside
  Lua) an explicit null are truthy or falsy in different ways in different
  languages, and a declaration about what may be done twice to hardware must
  not depend on that.
- **A driver that overrides `read` does not inherit the declaration.** It
  belongs to the code of one `read`. A subclass (or a Lua table that inherits
  through a metatable) that defines its own `read` is undeclared until it
  says `true` itself; one that keeps the parent's `read` keeps the parent's
  declaration.
- Each language package tests the values `"false"` and `0` (both `config`)
  and the subclass that overrides `read` (`retry` on it is `config`).

**AWK has no declaration**: an AWK program's own driver is a function
its loop calls, the session schedules only the built-in drivers, and so
`retry` never applies to it. The order after a failed read is fixed: first the
`RESET_VM` and the [after-a-fault](#after-a-fault) handling of §5, then the
backoff, then the re-read.

**Threshold bounds agree in all five languages.** A channel's scale is a power
of ten. A bound is read as decimal text (`-?digits[.digits]`; a number is first
written in its shortest round-trip form, except in Lua, where `%.14g`, which is
not that, is adequate for bounds) and turned into the channel's
integer by moving the decimal point, never by multiplying a float, so `30.1`
with scale 100 is exactly 3010. More decimal places than the scale holds, or an
exponent, is `config`.

### Failure policy

A `System` opens and closes its devices together.

- `on_error` **defaults to `stop`**; every other policy is chosen by name.
  `stop` is the one policy that is valid with and without actuators and that
  fails safe, which is why it may be a default when `load` and `safe` may not.
  Without actuators the other choice is `skip` (the
  tick carries the error for that device and the schedule continues). With an
  actuator the choices are those of [After a fault](#after-a-fault). No cached
  reading ever replaces a failed one.
- Each actuator declares a **safe state**. When a system stops for any reason
  it drives every actuator to it, if the link is alive, then closes. `close()`
  writes the off duty to a PWM output explicitly before releasing it
  ([PWM LEDs](#pwm-leds)).
- Errors during close are collected and reported with the original error,
  never instead of it. If one device fails to open, those already open are
  closed.
- With the link gone the host can do nothing to an output. Link loss leaves outputs held;
  a board-side link-loss release is open question 8.

## 2. One example, five languages

Uno R4 WiFi: a BME280 and an LSM6DSOX on the Qwiic bus (bus 1), a button on pin
2 and an LED on pin 13. Two parts, neither needing held resources:

1. **A logger on the host.** For a minute, read temperature once a second and
   acceleration five times a second; print the four-sample mean temperature,
   say when it is above 30.0 °C (until below 29.5), and when the board is
   tipped (z acceleration under 0.5 g).
2. **A rule on the board.** For about ten seconds the LED follows the button,
   with no host round trips.

The names are the proposed API.

**Python**

```python
def run(board, clock):
    i2c = board.i2c(1)
    with System(clock=clock, on_error="skip") as s:
        s.add("env", Bme280(i2c.device(0x76)))
        s.add("imu", Lsm6dsox(i2c.device(0x6A), accel_range_g=2,
                              gyro_range_dps=250, rate_hz=104))
        mean = moving_average("temperature", 4)
        warm = threshold("temperature", above_c=30.0, below_c=29.5)
        for tick in s.schedule({"env": 1000, "imu": 200}, count=300):
            for name, error in tick.errors.items():
                print(name, error.kind)
            if "env" in tick:
                t = mean.push(tick["env"])
                if t is not None:
                    print(f"{t.temperature_c:.2f} °C{' warm' if warm.push(t) else ''}")
            if "imu" in tick and tick["imu"].accel_z_g < 0.5:
                print("tipped")

    rule = mirror(Button(board.pin(2).input(pull="up"), active="low"),
                  Led(board.pin(13).output(), active="high", safe="off", load="indicator"))
    board.deploy(rule.loop(pause_ms=10, times=1000), mode="foreground")
```

**Ruby**

```ruby
def run(board, clock)
  i2c = board.i2c(1)
  Devices::System.open(clock: clock, on_error: :skip) do |s|
    s.add(:env, Devices::Bme280.new(i2c.device(0x76)))
    s.add(:imu, Devices::Lsm6dsox.new(i2c.device(0x6A), accel_range_g: 2,
                                      gyro_range_dps: 250, rate_hz: 104))
    mean = Devices.moving_average(:temperature, 4)
    warm = Devices.threshold(:temperature, above_c: 30.0, below_c: 29.5)
    s.schedule({env: 1000, imu: 200}, count: 300) do |tick|
      tick.errors.each { |name, error| puts "#{name} #{error.kind}" }
      if tick[:env] && (t = mean.push(tick[:env]))
        puts format("%.2f °C%s", t.temperature_c, warm.push(t) ? " warm" : "")
      end
      puts "tipped" if tick[:imu] && tick[:imu].accel_z_g < 0.5
    end
  end

  rule = Devices.mirror(Devices::Button.new(board.pin(2).input(pull: :up), active: :low),
                        Devices::Led.new(board.pin(13).output, active: :high, safe: :off, load: :indicator))
  board.deploy(rule.loop(pause_ms: 10, times: 1000), mode: :foreground)
end
```

**Elixir** — the system is a supervised process; operators are immutable
values. The module is `DeviceSystem`, so it does not shadow `System`.

```elixir
def run(board, clock) do
  i2c = Board.i2c(board, 1)

  DeviceSystem.with_system([clock: clock, on_error: :skip], fn s ->
    :ok = DeviceSystem.add(s, :env, {Bme280, i2c: I2c.device(i2c, 0x76)})
    :ok = DeviceSystem.add(s, :imu, {Lsm6dsox, i2c: I2c.device(i2c, 0x6A),
                                     accel_range_g: 2, gyro_range_dps: 250, rate_hz: 104})

    ops = {Op.moving_average(:temperature, 4),
           Op.threshold(:temperature, above_c: 30.0, below_c: 29.5)}

    s
    |> DeviceSystem.schedule(%{env: 1000, imu: 200}, count: 300)
    |> Enum.reduce(ops, fn tick, ops ->
      Enum.each(tick.errors, fn {name, error} -> IO.puts("#{name} #{error.kind}") end)

      case tick.readings do
        %{imu: imu} -> if Reading.accel_z_g(imu) < 0.5, do: IO.puts("tipped")
        _ -> :ok
      end

      log_temperature(tick.readings, ops)
    end)
  end)

  rule =
    Rule.mirror({Button, pin: Board.input(board, 2, pull: :up), active: :low},
                {Led, pin: Board.output(board, 13), active: :high, safe: :off, load: :indicator})

  Board.deploy(board, Rule.loop(rule, pause_ms: 10, times: 1000), mode: :foreground)
end

defp log_temperature(%{env: env}, {mean, warm}) do
  case Op.push(mean, env) do
    {mean, nil} ->
      {mean, warm}

    {mean, t} ->
      {warm, hot} = Op.push(warm, t)
      IO.puts("#{Reading.temperature_c(t)} °C#{if hot, do: " warm"}")
      {mean, warm}
  end
end

defp log_temperature(_readings, ops), do: ops
```

A `link` error crashes the system process; its supervisor restarts it with a
backoff and a restart intensity limit, so a missing board cannot spin.

**Lua** — `devices.with` closes on every exit, including an error.

```lua
local function run(board, clock)
  local i2c = board:i2c(1)
  devices.with({ clock = clock, on_error = "skip" }, function(s)
    s:add("env", devices.bme280(i2c:device(0x76)))
    s:add("imu", devices.lsm6dsox(i2c:device(0x6a),
      { accel_range_g = 2, gyro_range_dps = 250, rate_hz = 104 }))
    local mean = devices.moving_average("temperature", 4)
    local warm = devices.threshold("temperature", { above_c = 30.0, below_c = 29.5 })
    for tick in s:schedule({ env = 1000, imu = 200 }, { count = 300 }) do
      for name, err in pairs(tick.errors) do print(name, err.kind) end
      local t = tick.env and mean:push(tick.env)
      if t then
        print(string.format("%.2f °C%s", t.temperature_c, warm:push(t) and " warm" or ""))
      end
      if tick.imu and tick.imu.accel_z_g < 0.5 then print("tipped") end
    end
  end)

  local rule = devices.mirror(
    devices.button(board:pin(2):input({ pull = "up" }), { active = "low" }),
    devices.led(board:pin(13):output(), { active = "high", safe = "off", load = "indicator" }))
  board:deploy(rule:loop({ pause_ms = 10, times = 1000 }), { mode = "foreground" })
end
```

**AWK** — names instead of objects. Every exit path closes the system:
`bvm_system_close` is safe to call twice, and `END` runs it after any `exit`.

```awk
BEGIN {
    bvm_check(bvm_open(config))
    bvm_check(bvm_device("env", "bme280", "i2c=1 address=0x76"))
    bvm_check(bvm_device("imu", "lsm6dsox", "i2c=1 address=0x6a accel_range_g=2 gyro_range_dps=250 rate_hz=104"))
    bvm_check(bvm_system("on_error=skip"))
    while (bvm_tick("env=1000 imu=200", 300)) {
        if (bvm_field("env.error") != "") print "env", bvm_field("env.error")
        if (bvm_field("imu.error") != "") print "imu", bvm_field("imu.error")
        if (bvm_has("env") && bvm_moving_average("mean", "env.temperature", 4)) {
            hot = bvm_threshold("warm", "mean.temperature", "above_c=30.0 below_c=29.5")
            printf "%.2f °C%s\n", bvm_field("mean.temperature") / bvm_field("mean.temperature.scale"), hot ? " warm" : ""
        }
        if (bvm_has("imu") && bvm_field("imu.accel_z") / bvm_field("imu.accel_z.scale") < 0.5)
            print "tipped"
    }
    bvm_system_close()
    bvm_check(bvm_deploy("mirror button=2 pull=up active=low led=13 led_active=high led_safe=off led_load=indicator pause_ms=10 times=1000", "foreground"))
    exit 0                              # run END without reading any input
}
END { bvm_system_close(); bvm_close() }
```

The application boundary (opening the port, choosing the clock) is outside
`run`, so the same code drives a serial board or the virtual board.

## After held resources (a) is approved

**Nothing in this section is promised, and no language package depends on it.**
With `held_resources` an actuator can share a system with sensors: light the
LED when the mean temperature is high or the board is tipped.

```python
def run(board, clock):
    i2c = board.i2c(1)
    with System(clock=clock, on_error="stop") as s:
        s.add("env", Bme280(i2c.device(0x76)))
        s.add("imu", Lsm6dsox(i2c.device(0x6A), accel_range_g=2,
                              gyro_range_dps=250, rate_hz=104))
        led = s.add("led", Led(board.pin(13).output(), active="high", safe="off",
                               load="indicator"))
        mean = moving_average("temperature", 4)
        warm = threshold("temperature", above_c=30.0, below_c=29.5)
        for tick in s.every(period_ms=1000, names=["env", "imu"], count=60):
            if "env" not in tick or "imu" not in tick:
                continue
            t = mean.push(tick["env"])
            if t is None:
                continue
            led.set(warm.push(t) or tick["imu"].accel_z_g < 0.5)
```

The other four languages add the same two things to §2's program, the LED
device and the `set`:

| Language | Add | Set |
| --- | --- | --- |
| Ruby | `led = s.add(:led, Devices::Led.new(board.pin(13).output, active: :high, safe: :off, load: :indicator))` | `led.set(on)` |
| Elixir | `DeviceSystem.add(s, :led, {Led, pin: Board.output(board, 13), active: :high, safe: :off, load: :indicator})` | `DeviceSystem.set(s, :led, on)` |
| Lua | `local led = s:add("led", devices.led(board:pin(13):output(), { active = "high", safe = "off", load = "indicator" }))` | `led:set(on)` |
| AWK | `bvm_device("led", "led", "pin=13 active=high safe=off load=indicator")` | `bvm_set("led", on)` |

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
    .above_raw(40_000).set(Led(board.pin(13).output(), active="high", safe="off",
                              load="indicator"))
board.deploy(rule.loop(pause_ms=10, times=1000), mode="foreground")
```

`pause_ms` is a **pause between iterations**, not a period: `time.sleep_ms`
takes a `u16` (65,535 ms at most), and computing the time remaining in a period
needs BVM24 D2.

| Mode | V1 | Stopping | `forever` |
| --- | --- | --- | --- |
| `foreground` | the host waits for the halt and gets the value | not possible mid-run; bounded by `times` | refused |
| `background` | **refused everywhere** until BVM27 lands or a feature bit advertises it: the Uno R4 SerialUSB and UART servers share a board id but only one advances a run | `rule.stop()` sends `STOP`, which releases outputs | allowed then |
| `stored` | **refused**: nothing runs a stored program. When something does, it needs `Shipping` admission | a way to stop a boot autorun is part of that design | allowed then |

A foreground rule is timed the same way as any [transaction](#bus): its
worst-case duration comes from the loop bound and the pauses. §2's rule runs about ten seconds, the client defaults are one to
five, and the firmware ignores `time_budget_ms`. The host also sets the instruction
budget from the loop bound and reports a run that exhausts it as an error.
While a rule occupies the board, any device operation on it fails with `busy`.
A rule's module is held to the same upload cap as any other.

V1 rules: mirror or debounce a button onto an output; wait for a press with a
bound; compare an ADC sample with a constant raw code and drive a GPIO; pass an
ADC sample to a PWM duty; blink. Physical units are converted to raw codes by
the host when the rule is built, and `plan()` shows the code chosen.

| Rule | Each iteration | Value at halt |
| --- | --- | --- |
| `mirror(button, led)` | the LED is on while the button reads pressed | none |
| `debounce(button, led, samples)` | the LED changes only after the button has read the same for `samples` iterations in a row; `samples` is 2..255 | none |
| `wait_press(button)` | drives nothing; halts at the first iteration that reads pressed | 1 if pressed, 0 if `times` iterations passed |
| `when(analog).above_raw(code).set(led)` | the LED is on when the sample is greater than `code`, off otherwise (strict); `code` is 0..65535 | none |
| `when(analog).below_raw(code).set(led)` | the LED is on when the sample is less than `code`, off otherwise | none |
| `follow(analog, led)` | the PWM duty is the sample. The LED must be on a PWM handle and `active="high"`: an inverted duty is a computed value, which needs BVM24 D2. During the loop the duty is the sample; the LED's `brightness_permille` is used only for `safe="on"` at the end | none |
| `blink(led)` | the LED changes state, starting on | none |

Every rule is finished with `.loop(pause_ms, times)`: `pause_ms` is 0..65535
(a `u16`), `times` is 1..65535. `times="forever"` is `config` in
`foreground`. A rule's devices are constructed and
**not opened**, and belong to no `System`; `deploy` claims their handles for
the run. When the loop ends, the module drives each output's safe state and
halts; the halt releases the pin.

`board.deploy(rule, mode)`: `mode` is required. In `foreground` it returns a
**rule result** with one field, `value`: the integer the module halted with,
or nothing for a rule whose value is "none" above. `rule.plan()` sends nothing
and returns `module_bytes`, `exchanges`, `worst_case_ms`, the raw codes chosen,
and `ejects` (true, or the first reason it does not). `rule.stop()` is for a
background run; with none running it is `config`.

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
uses `board-vm-eject`; drivers add no second code generator. Ejected code is
held to the same [latch-before-direction](#what-an-actuators-state-means) rule
as the interpreted rule it came from.

## 5. Errors

One taxonomy: exceptions (Python, Ruby), tagged tuples (Elixir), error tables
(Lua), `BVM_ERROR_KIND` (AWK). Every error carries the device, part, bus or
pin, operation, any board code, message and offset, and
**`effect: not_sent | unknown`** (whether the board may have acted).

| Field | Holds |
| --- | --- |
| `kind` | a name from the table below |
| `effect` | `not_sent` or `unknown` |
| `message` | a sentence for a person |
| `device` | the name the device was added under |
| `part` | the driver: `bme280`, `led`, ... |
| `bus`, `address` | for an I²C part |
| `pin` | for a pin |
| `operation` | `open`, `read`, `set`, `close`, `transact`, `scan`, `deploy`, `schedule` |
| `step` | the failing step of the transaction, in words ("reading register 0xD0") |
| `board_code` | the board's error code |
| `offset` | the bytecode offset the board reported |
| `raw` | the bytes read, for `reading_out_of_range` and `malformed_reading` |
| `reset` | after `board_fault` and `internal`: `ok` when the `RESET_VM` the library then sent succeeded, `failed` when it did not |
| `close_errors` | the errors collected while closing, attached to the original error |

`kind`, `effect` and `message` are always present. A field that does not apply
is **absent**, never zero or empty.

**No BVM26 kind has the name of a BVM04h kind.** BVM04h's `out_of_range` means
a request argument out of range and maps to `config`. The driver's kind for a
converted value outside the part's range is therefore
`reading_out_of_range`. On a session line `kind=out_of_range` is always
BVM04h's, so Lua and AWK cannot confuse the two. Every BVM04h kind **except
`board`** maps to exactly one kind here. `board` is not one thing: it carries
the board's code, and the [board code table](#board-codes) maps every code.

| Kind | When | Effect | Comes from (BVM04h kinds) |
| --- | --- | --- | --- |
| `config` | bad option, value, pin, bus, address, a double claim, `scan()` with an actuator claimed, a transaction too long for the transport, a `power` load without a link-loss release, an unclaimed address, or `asm` or a hex upload without raw authority | not_sent | `usage`, `bad_arguments`, `bad_number`, `out_of_range`, `bad_hex`, `raw_authority` |
| `unsupported_board` | unknown board, missing feature, outputs not held | not_sent | `unknown_capability` |
| `rule_too_large` | jump range, module size, locals | not_sent | `branch_out_of_range`, `too_many_words`, `module_too_large` |
| `busy` | a rule or a foreground run occupies the board | not_sent | `run_in_progress`, or a board code |
| `closed` | use after `close()` or after a link error | not_sent | the client's own |
| `schedule_exhausted` | a forever schedule yielded tick 2,147,483,647, its last number, and stopped | not_sent | the client's own |
| `board_refused` | the board answered a run with error `0x0200`, `0x0204` or `0x0101`, or with the status `budget_exceeded` or `faulted`. NACK, timeout and bad pin cannot be told apart until D6; the failing step is attached | unknown | a board code |
| `board_fault` | error `0x0400`, a fault of the board itself, including "resource cleanup failed": an output may still be driven | unknown | a board code |
| `board_feature_disagreement` | the board refused at upload what its own `HELLO_ACK` promised: a tooling fault, not the user's | not_sent | a board code |
| `wrong_chip`, `calibration` | chip id or calibration block | unknown | driver |
| `not_ready` | a bounded poll gave up, or "no measurement" | unknown | driver |
| `reading_out_of_range` | a converted value outside the part's range, or a step of the conversion that does not fit its type (§10); raw bytes attached | unknown | driver |
| `config_lost` | the part's configuration no longer matches | unknown | driver |
| `malformed_reading` | wrong type or length | unknown | driver |
| `link` | cannot connect, timeout, closed, bad frame, or a board that stopped answering | unknown | `connect`, `transport`, `protocol`, `unresponsive` |
| `board_reset` | see below | unknown | `reset_detected`, `session_lost`, or a board code |
| `board_unsafe` | `RESET_VM` failed after a `board_fault` or an `internal`; power cycle needed | not_sent | new |

#### Board codes

A board answers with one of BVM01's error codes. The kind depends on the code
and on the request that was being answered:

| Answer to | Requests |
| --- | --- |
| `upload` | `PROGRAM_BEGIN`, `PROGRAM_CHUNK`, `PROGRAM_END` |
| `run` | `RUN` |
| `any` | every request BVM01 lets a host send: those four, and `HELLO`, `CAPS_QUERY`, `STOP`, `RESET_VM`, `STORE_PROGRAM`, `RUN_STORED`, `READ_STATE`, `SUBSCRIBE`, `PING`, `BOOTLOADER_REBOOT`, `RUN_STATUS` and `PROGRAM_DROP` |

V1 sends no `STORE_PROGRAM`, `RUN_STORED`, `SUBSCRIBE`, `BOOTLOADER_REBOOT`
or `PROGRAM_DROP` (the last is reserved in BVM01); they are listed so
that "any" means every request and stays so when one of them is first used.
**A row for `upload` or `run` overrides the `any` row of the same code** for
that request.

| Code | BVM01 name | Answer to | Kind |
| --- | --- | --- | --- |
| `0x0001` | `InvalidFrame` | any | `link` |
| `0x0002` | `UnsupportedVersion` | any | `unsupported_board` |
| `0x0003` | `UnsupportedMessage` | any | `unsupported_board` |
| `0x0004` | `PayloadTooLarge` | any | `internal` |
| `0x0005` | `BadCrc` | any | `link` |
| `0x0006` | `Busy` | any | `busy` |
| `0x0007` | `NoSession` | any | `board_reset` |
| `0x0008` | `StaleSession` | any | `board_reset` |
| `0x0100` | `UnsupportedCapability` | upload | `board_feature_disagreement` |
| `0x0101` | `ResourceBusy` | any | `busy` |
| `0x0101` | `ResourceBusy` | run | `board_refused` |
| `0x0102` | `HandleNotFound` | any | `internal` |
| `0x0200` | `InvalidProgram` | upload | `internal` |
| `0x0200` | `InvalidProgram` | run | `board_refused` |
| `0x0201` | `InvalidBytecode` | any | `internal` |
| `0x0202` | `StackOverflow` | any | `internal` |
| `0x0203` | `StackUnderflow` | any | `internal` |
| `0x0204` | `BudgetExceeded` | run | `board_refused` |
| `0x0210` | `ProgramTooLarge` | upload | `internal` |
| `0x0211` | `ProgramSpaceUnavailable` | upload | `busy` |
| `0x0212` | `NoUploadInProgress` | upload | `board_reset` |
| `0x0213` | `ChunkOutOfOrder` | upload | `link` |
| `0x0214` | `ChunkOutOfRange` | upload | `internal` |
| `0x0215` | `ChunkConflict` | upload | `link` |
| `0x0216` | `UploadIncomplete` | upload | `internal` |
| `0x0217` | `ProgramCrcMismatch` | upload | `link` |
| `0x0218` | `ProgramNotLoaded` | run | `board_reset` |
| `0x0219` | `UploadDiscardedByRun` | upload | `busy` |
| `0x021A` | `UploadsUnavailableDuringRun` | upload | `busy` |
| `0x0221` | `BudgetNotAllowed` | run | `internal` |
| `0x0300` | `StorageUnavailable` | any | `board_fault` |
| `0x0301` | `StorageFull` | any | `board_fault` |
| `0x0400` | `BoardFault` | any | `board_fault` |

`0x0101` has two meanings, and the request tells them apart. Before anything
runs it is an admission refusal: something occupies the board (`busy`). As the
answer to a `RUN` it is the module's own call that was refused, because a pin,
bus or timer it opened is already owned (BVM22), so it is `board_refused`,
with the reset and the [after-a-fault](#after-a-fault) handling that kind
brings.

**The codes BVM27 adds** (BVM01, from `0x0006`), each with its reason. The
upload rows are what is left after the client's own recovery (BVM27 1.6) has
run and failed; a first occurrence the client recovers from is not an error
at all.

| Code | Why that kind |
| --- | --- |
| `Busy` | a foreground run in flight occupies the board, and the request was not served. Nothing changed |
| `NoSession` | the board has seen no `HELLO` since it booted: it reset under this session. Everything this session held is gone, so the caller must reopen |
| `StaleSession` | another `HELLO` has happened since this session's (another host, or a reset followed by a greeting). The board refused the `RUN` before anything started, but what this session held (its program, its claims' state, its outputs) can no longer be assumed, so it is treated as a reset and the caller must reopen. **A decision made in this revision, for the owner to review** |
| `ProgramTooLarge`, `ChunkOutOfRange`, `UploadIncomplete`, `BudgetNotAllowed` | the builder checked the module against the board's limits, the splitter cannot build such a chunk or stop early, and the library takes its budgets from the host table. Seeing one is the library's own defect |
| `ProgramSpaceUnavailable` | the loaded program occupies the room and the upload was not allowed to drop it. Nothing changed; the caller stops the rule or frees the program |
| `NoUploadInProgress` | the board lost the staging upload in the middle of this upload, which only another `HELLO` or a reset does |
| `ChunkOutOfOrder`, `ChunkConflict`, `ProgramCrcMismatch` | the bytes or their order did not survive the link, twice. A CRC-16 frame check passed and the module's CRC-32 did not, or a delayed duplicate arrived |
| `ProgramNotLoaded` | a `RUN` named a program the board does not hold. The library ran a module it had uploaded, so the slot was lost: a reset, or another host's commit |
| `UploadDiscardedByRun`, `UploadsUnavailableDuringRun` | a run on the board took the upload's room or its turn. V1's library starts no background run, so the run is someone else's; the board is occupied |

**Anything else is `board_fault`**: a code with no row for that answer
(`0x0100` to a run, `0x0204` to an upload) and a code BVM01 does not list.
`board_fault` is the default because it is the kind that assumes the least:
the library resets the VM and marks every actuator not driven. The table is
total over BVM01's codes, and the fixture's checker reads BVM01 to hold it
there. One answer is refined by another rule: an error
answer to the `RESET_VM` that follows a `board_fault` is `board_unsafe`.
(An earlier revision also read a re-run of a cached module answered `0x0200`
with no offset as `board_reset`. BVM27 gives that case typed answers,
`NoSession` and `ProgramNotLoaded`, which are rows of the table.)
The codes the library should never see (`0x0004`, `0x0102`, `0x0201` to
`0x0203`, and `0x0200` at upload) are `internal`: the builder checked those
things before sending.

**A run that is answered with a report, not an error, has a status**
(BVM01's `RunReport`), and every status has an outcome too. V1 runs only in
the foreground, so a report that says the program is still running, or was
stopped by a host that sent no `STOP`, is a defect.

| Run status | Outcome | Then |
| --- | --- | --- |
| `halted` | `ok` | the results are read |
| `running` | `internal` | a foreground run cannot return while it runs |
| `stopped` | `internal` | nothing in V1 stops a foreground run |
| `budget_exceeded` | `board_refused` | [after a fault](#after-a-fault): BVM22 released everything, held or kept |
| `faulted` | `board_refused` | the same |

**The session kinds BVM27 and this document add to BVM04h** map as the
kind table says, for these reasons:

| Session kind | Kind | Why |
| --- | --- | --- |
| `reset_detected` | `board_reset` | it is the same finding: the boot nonce changed, or the board answered `NoSession` |
| `session_lost` | `board_reset` | another `HELLO` has happened, so another host or a reset invalidated what this session held and the caller must reopen. **A decision made in this revision, for the owner to review** |
| `unresponsive` | `link` | no answer after the retries: the caller cannot tell a dead board from a dead cable, and `link` closes every handle |
| `run_in_progress` | `busy` | a foreground run occupies the session and the line never reached the board. **A decision made in this revision, for the owner to review** |
| `raw_authority` | `config` | the caller asked for a raw upload or `raw on` without the grant; nothing was sent |

**Under raw authority the user writes the module** (§7's `asm`), so what would
be the library's own defect is the user's mistake. For a module assembled from
the user's `asm` words, and only for that:

| Under raw authority | Kind |
| --- | --- |
| the session kinds `unknown_op`, `bad_label`, `duplicate_label`, `unknown_label`, `invalid_module` | `config`: nothing was sent |
| the board codes `0x0200` (at upload too), `0x0201`, `0x0202`, `0x0203` | `board_refused`: the board refused the user's module |

#### What an operation may raise

Each operation has its **own** kinds, listed here. An operation that
**exchanges** frames with the board may also raise any of the exchange set:
`busy`, `unsupported_board`, `board_feature_disagreement`, `board_fault`,
`board_reset`, `board_unsafe`, `link`, `internal`. They are not repeated in each row.

| Operation | Own kinds | Exchanges |
| --- | --- | --- |
| `bme280` `open` | `closed`, `config`, `wrong_chip`, `calibration`, `not_ready`, `malformed_reading`, `board_refused` | yes |
| `bme280` `read` | `config`, `closed`, `not_ready`, `reading_out_of_range`, `malformed_reading`, `board_refused` | yes |
| `bme280` `close` | none | no |
| `lsm6dsox` `open` | `closed`, `config`, `wrong_chip`, `malformed_reading`, `board_refused` | yes |
| `lsm6dsox` `read` | `config`, `closed`, `config_lost`, `not_ready`, `malformed_reading`, `board_refused` | yes |
| `lsm6dsox` `close` | none | no |
| `button` `open` | `closed`, `config`, `malformed_reading`, `board_refused` | yes |
| `button` `read` | `config`, `closed`, `malformed_reading`, `board_refused` | yes |
| `button` `close` | none | no |
| `led` `open` | `closed`, `config`, `malformed_reading`, `board_refused` | yes |
| `led` `set` | `closed`, `config`, `malformed_reading`, `board_refused` | yes |
| `led` `close` | `closed`, `config`, `malformed_reading`, `board_refused` | yes |
| `analog` `open` | `closed`, `config`, `malformed_reading`, `board_refused` | yes |
| `analog` `read` | `config`, `closed`, `malformed_reading`, `board_refused` | yes |
| `analog` `close` | none | no |
| `bus` `transact` | `config`, `rule_too_large`, `closed`, `not_ready`, `malformed_reading`, `board_refused` | yes |
| `board` `deploy` | `config`, `rule_too_large`, `closed`, `board_refused` | yes |
| `rule` `plan` | `config`, `rule_too_large`, `unsupported_board` | no |
| `rule` `stop` | `config` | yes |
| `system` `add` | `config` | no |
| `system` `schedule` | `config`, `closed`, `schedule_exhausted` | yes |
| `system` `every` | `config`, `closed`, `schedule_exhausted` | yes |
| `system` `stop` | none | yes |
| `system` `close` | none | yes |
| `reading` `value` | `config` | no |
| `reading` `unit` | `config` | no |
| `reading` `scale` | `config` | no |

A sensor's `close()` sends nothing: nothing of a sensor's is held on the board
between transactions, so there is nothing to release (the part itself is left
as configured). **An actuator's `close()` can fail**, because it drives the
off level and releases the pin. When it does, it reports the error (`link`,
`board_fault` or another of the exchange set), the device is closed all the
same, and its last state is `unknown`: the library does not claim the pin was
released. A schedule under `stop` also raises whatever the failing read
raised. Every kind that `retry` re-reads is raised by some sensor's `read`.

Session errors only the library itself can cause are defects and surface as
`internal` (a user's own `asm` under raw authority is the exception, in the
table above): the line it wrote (`empty_request`, `line_too_long`,
`invalid_utf8`, `unknown_request`), its assembly (`unknown_op`, `bad_label`,
`duplicate_label`, `unknown_label`) and its module (`invalid_module`). So that
a user's value can never cause one, a device name is checked first: 1 to 32
characters, `[a-z][a-z0-9_]*`, else `config`. The effect of `internal` is
**`unknown`**: a defect can show itself at any point, so the library does not
claim that nothing was sent.

**A defect in the library is not a reason to leave an output on.** After
`internal` every handle on that board is `closed`, and a user who sees
`closed` reads it as "nothing of mine is driven". Without (a) that is already
true. With a kept or held output it is true only if the board is told, so the
library **first sends one best-effort `RESET_VM`**, exactly as after
`board_fault`, and only then closes the handles. The error reports both
outcomes: the defect, and in its `reset` field whether the reset succeeded. If
the reset fails, the board is `unsafe` as below, and `board_unsafe` wins over
`closed` for every later operation, because its message is the one the user
must read. What each of the three kinds that end a session's work is followed
by:

| After | Sent first | Handles then | If that reset fails |
| --- | --- | --- | --- |
| `board_fault` | `RESET_VM`, once | `open` | `board_unsafe` |
| `internal` | `RESET_VM`, once, best effort | `closed` | `board_unsafe` |
| `link` | `nothing`: there is no link to send on | `closed` | `nothing` |

- After `board_refused` the library resets the VM before the next operation,
  and applies [After a fault](#after-a-fault) to any actuator.
- After `board_fault` it sends `RESET_VM` once and reports both outcomes.
  **What a successful `RESET_VM` proves is conditional on BVM22 step 1's fix**
  (#24175, branch `claude/bvm22-step1`, not merged): the device calls its
  `fault_stop` hook when a release fails, and `RESET_VM` may then abandon
  resources that are not pins. With that fix, success means the pins were
  released or **fault-stopped**: undriven (high impedance), except the
  transport pins, which stay as the link needs them (BVM22 also leaves
  reserved pins, and the Pico W's wireless pins, alone). Actuators are
  `not_driven` and the session continues. **Fault-stop does
  not make an output safe.** High impedance is an "undriven" result, not a safe
  state: what the wire then does depends on the circuit. Power loads are refused
  today, so this applies only to indicators. Abandoning a socket means the board
  forgets it without closing it: a remote peer may be left with an open
  connection until it times out, and no pin is driven. The board reports
  abandoned sockets as an error answer, which the next point treats as a
  failure. Without the fix, a successful `RESET_VM` proves nothing, so held
  outputs are not claimed for a board that lacks it.
- If that `RESET_VM` **fails** (an error answer or no answer), the board is
  `unsafe`: every further operation on that board object is refused as
  `board_unsafe` before anything is sent, the message says **power-cycle the
  board**, and no output is ever reported safe or not driven, only `unknown`.
  Reopening after the power cycle is a new board object; the library cannot
  check that the cycle happened.
- After `link`, every handle on that board is `closed`; reopening reads chip
  ids and calibration again.
- **Unplugged** is not a kind: the library reports what failed, not a physical
  cause (BVM18).
- **Silent reset.** A board can reset without the host's port failing (for
  example behind a USB bridge). Two checks detect it. The board says so: after
  a reset it answers `NoSession` to an upload or a `RUN` until it has seen a
  `HELLO`, and a `RUN` of a cached module whose slot is gone is answered
  `ProgramNotLoaded` (BVM27 1.7 and 2.3; both are `board_reset`). And
  at a configurable interval (`clock_check_ms`, an option of the `System`:
  1,000 to 3,600,000, default 10,000, or `off`) the scheduler reads `time.now_ms` and raises `board_reset` when board time
  advanced by less than host time since the last check, beyond a stated
  tolerance (modulo the clock's wrap). Not every tick: the check doubles the
  traffic of a one-sensor loop and evicts the single program slot. A reset can
  therefore go unnoticed for up to one interval. Both are detections, not
  proofs. The second is off
  in a system with an actuator on a board without `held_resources`. Open
  question 4 is the proper fix.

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
and register. A GPIO or PWM output has **three states**, high (or a duty), low
and undriven, and every release is recorded with the output's history, so the
fakes serve whichever way held outputs is decided; the trait therefore has
release operations as well as writes. No firmware image links these crates.

**As built (F1).** Choices this section did not fix:

- A `FaultPlan` belongs to one part or one pin. A rule counts the transactions
  its selector matches (any, or a first register), from 0, so the any-register
  selector gives the plain transaction index. A transaction attempted while the
  part is unplugged or the bus is stuck is not counted, and a `DataNack` rule
  counts only writes long enough to take it.
- A fault the part or pin cannot act out is refused when the plan is handed
  over, and `took_effect` reports how often each rule changed something.
  `NeverReady` holds back new results (the data registers keep the old ones);
  an idle part still reads idle. `connect` does not overwrite a pin's fault plan.
- A part that goes away inside a transaction (unplug or power blink) looks as
  it does to a real controller: `AddressNack` during an address byte,
  `DataNack` during a written byte, and during a read **success with 0xFF**
  for that byte and the rest. So a library or driver must validate data itself
  (chip id re-check, plausibility, all-0xFF detection); the bus will not tell
  it. A write-then-read has a second address byte after the repeated start.
  A board reset inside a transaction is a `BoardReset`. H1 should confirm the
  read-phase behaviour on real controllers.
- A stuck bus is the error `NoResponse`, which a virtual board must turn into
  silence. It stays stuck until bus recovery or an explicit clear.
- A forced BME280 measurement takes the data sheet's maximum time.
- Known answers: temperature and pressure compensation use the BMP280 data
  sheet's worked example (BST-BMP280-DS001-26, section 3.12). **Humidity has
  none**: the BME280 data sheet gives no example and `oracle.py` is not on this
  branch, so it rests on agreement between the integer formulas (inside the
  fake) and the floating-point formulas (in the tests), with invented
  `h1`–`h6` calibration values.
- Property tests use the crate's own seeded generator; `proptest` is not in the
  workspace lock file.

`board-vm-virtual` is the only virtual board: it takes the Elixir NIF's virtual
board out of that crate (the old `SimHal` is deleted), `sim://` uses it, so
values come back, and Python and Ruby extensions expose it as a transport with
`transact(frame)`. Because it is the same runtime, it follows the firmware's
release rules; item F2 therefore needs BVM22 step 1, so that the fake releases
by BVM22's table and not by today's accident.

### It must not be kinder than a real board

- The profile is the board's real adapter and limits: features, pins, buses,
  frame and program size, handles. It serves through the same
  `DeviceStreamEndpoint` buffer sizes as the firmware, so a module over 248
  bytes fails in the fake as on a board.
- Error mapping: the function that turns a `Wire` failure into a `HalError`
  moves into `board-vm-uno-r4`, and both the firmware and the fake backend call
  it. Under `uno-r4-wifi` a NACK is `UnsupportedMode`.
- A stuck bus gives **no response** under that profile (no bound of the real
  `Wire` is verified), so the client sees `link`. Item BT's timeout is what real boards
  must have before I²C is used on them.
- H1 records hardware bus transcripts and replays them into the fakes.

**As built (F2a).** `board-vm-virtual` holds the board; the scenario parser
(F2b), `sim://` (F2c) and the Elixir NIF (F2d) follow.

- What the Uno R4 WiFi firmware admits is `board_vm_uno_r4::wifi_firmware`,
  which the firmware and the virtual board both call (see "Uno R4 WiFi pins
  and buses" below).
- The Uno R4 WiFi's `CAPS_QUERY` report does not fit the firmware's 256-byte
  payload buffer, so it is answered with a board fault, here as there.
- **`uno-r4-wifi` mirrors a firmware. `esp32`, `pico` and `pico-w` are
  unqualified profiles:** a HAL adapter over fakes, offering GPIO and time
  only, and they may be kinder than a future port. Nothing run on them is
  evidence about a board; conformance claims (I1, tutorials) rest on
  `uno-r4-wifi`. No real ESP32 or Pico backend exists to mirror (#24249).
- **Unconfirmed until H1**, like the latch: PWM and ADC pin admission and the
  scaling of an ADC sample to 16 bits are decided in the board's C bridge, so
  the virtual board may be kinder.
- A `RUN` over the host's instruction budget gets no reply. That silence is
  the simulator's limit, not the board's.
- The server's buffer sizes are `board_vm_uno_r4::wifi_firmware::SERVER_*`,
  which the firmware and the virtual board both use.
- **F2d:** Elixir's `Sim.new` defaults to `esp32` until BVM22 3.4 (which
  removes `CAPS_QUERY`, #24245) and 3.6 land, then switches to
  `uno-r4-wifi`.
- A peripheral with no fake (DAC, SPI, UART, LED matrix, storage) is not
  offered.
- A stuck I²C bus hangs the board until it is restarted: no reply, no
  releases, outputs as they were. A restart does not free the bus. BT's bound
  goes in `wifi_firmware::I2C_BOUND_MS`, and the virtual board then fails the
  call within it instead. A stuck **pin** is an ordinary failure: the
  firmware's ADC poll is bounded.
- A restart during a request loses its reply.

BT owes two things to that constant. The firmware's C bridge must take the
same number (passed through, or asserted equal). And if BT recovers by
resetting the board rather than failing the call, the constant needs a second
shape: a program sees those two differently.

**As built (F2d).** The Elixir NIF holds `board-vm-virtual`; its own recording
HAL is gone.

- `Sim.new` takes `:profile` or `:scenario`, using the crate's `Profile` and
  `VirtualBoard::from_scenario`; there is no second list of names and no
  second parser. `Sim.hung?/1` and `Sim.restart/1` expose the stuck-bus hang
  and the reset button.
- A background run advances only on `Sim.poll/2`, unlike `sim://`, which gives
  it slices on its own: the BEAM host owns the clock of a board it holds.
- **Known divergence from `sim://` (#24258).** `Transport.Fake` does not tick
  either, although it stands where `sim://` does: a `Board` process over it
  sees a background run frozen between requests, which neither `sim://` nor a
  real board does. Host code tested only on `Transport.Fake` can assume
  something false about a board.
- Changed meanings in the Elixir tests: a floating input reads as noise; a
  run that ends releases open pins; the board is the ESP32's in name and size.
- **The 249-byte row** is about one upload chunk: its echo does not fit the
  256-byte reply. A longer module sent in chunks that fit is accepted up to
  the profile's program size, as the Elixir SDK sends it.

### One timebase

The virtual board takes the same injected clock as the host scheduler: a host
sleep and an on-board `sleep_ms` advance one virtual time. Board time is that
virtual time minus the time of the last boot, so a simulated reset puts the
board's clock back to zero while the host's runs on. `sim://` and AWK's
`bvm_tick` (paced inside the session program) use it too.

### Scenarios

Text passed in as a string (the library reads no file). Unknown words and keys
are refused; the same scenario and seed give the same bytes.

```text
board uno-r4-wifi
i2c 0 0x76 bme280   seed=7 temperature_centi_c=2900..3100
i2c 0 0x6a lsm6dsox seed=11
i2c 0 0x18 script   reg.0x07=0400 reg.0x05=c191
adc A0 ramp 0..65535 step=256
fault i2c 0 0x76 nack register=0xF7 at=5 count=1
```

A button goes on any header pin of the Uno R4 WiFi (below). On an unqualified
profile:

```text
board esp32          # unqualified: not evidence about a board
gpio 4 button press_at_ms=100,900 bounce_us=500
```

#### Uno R4 WiFi pins and buses (#24247)

The source of the pin map is `g_pin_cfg` and `pins_arduino.h` in
`variants/UNOWIFIR4` of the Arduino Renesas core 1.5.3.

| Pins | RA4M1 | Offered |
| --- | --- | --- |
| D0, D1 | P301, P302 | input, output, pull-up |
| D2 to D7 | P104 to P107, P111, P112 | input, output, pull-up |
| D8, D9 | P304, P303 | input, output, pull-up |
| D10 | P103 | input, output, pull-up |
| D11, D12 | P411, P410 | input, output, pull-up |
| D13 (LED) | P102 | input, output, pull-up |
| A0 to A3 (D14 to D17) | P014, P000, P001, P002 | input, output, pull-up |
| A4, A5 (D18, D19) | P101, P100 | input, output, pull-up; I2C bus 0 SDA, SCL |
| D26, D27 | P400, P401 | I2C bus 1 (Qwiic) SCL, SDA only |

- No pull-down: the RA4M1 has none.
- Not pins: D20 (voltage sense), D21 (USB switch), D22 and D23 (Serial1, the
  UART server's protocol), D24 and D25 (WiFi module), D28 to D38 (LED matrix).
  The SerialUSB server's protocol uses the native USB pins, which are not
  numbered, so D0 and D1 are free.
- A read samples the pin, whichever way it is set. A write to a pin that is
  not an output is `UnsupportedMode`, and nothing is latched.
- **Latch before direction.** Opening an output leaves the pin undriven and
  records the claim; the first write sets level and direction in one register
  write.
- A pin is taken from a peripheral in two writes (`PMR` to 0, then the rest),
  and each change is read back, every bit but the input level.
- The bridge's release and pin-function lookup reach D0 to D19, D26 and D27
  and nothing else.
- **One clock** (#24257): the Cortex-M4 cycle counter, taken to run at
  48 MHz. Sleeps, `now_ms` and the C++ core's `micros()` and `millis()` all
  read it (`board_vm_uno_r4::cycle_clock`); no time is counted in loop passes.
  If the counter is absent or stopped, every wait on it still ends, but its
  length is unknown: a program's sleep then faults the run (`BoardFault`), and
  the clock latches as lost until reboot, so `time.now_ms` faults
  (`BoardHal::read_clock_ms`) and the runtime's own `now_ms` stops instead of
  advancing with reads. Status blinks and fault loops ignore it, having nobody
  to tell. `now_ms` is time since boot while something reads the clock every
  89 s (the counter's wrap): sleeps, the SerialUSB server's idle loop and the
  Serial1 UART server's receive wait do (#24261: that wait has no limit, so
  the UART driver takes an idle hook and calls it on every poll; the server
  passes a clock read). The stream probes replay scripted bytes and then
  blink, which sleeps; neither waits on a line. So `Wire`'s 100 ms transfer timeout is 100 ms; **unverified on
  a board**, as is what a stuck bus does after it.
  `wifi_firmware::I2C_BOUND_MS` stays `None` until it is measured.
- **After a clock loss**, a run report's `elapsed_ms` stops growing while its
  status stays `running`: a run that neither sleeps nor asks the time goes on,
  and nothing ends it for time until BVM27's stuck-clock test (W5). Ejected
  code faults where the VM does (#24264): `bvm_hook_now_ms` writes the time
  through a pointer and returns a negative value when the clock is lost.
- **Rehearsed on `sim://`** (#24257): the scenario line
  `fault clock lost at_ms=<t> until_reset|permanent` makes the virtual board
  behave as above from
  `t`: a program's sleep (after the wait) and `time.now_ms` are `BoardFault`,
  `now_ms` stands at `t`. A reset after `t` clears that latch, and the last
  word, which has no default, says what follows: `permanent` is a board with
  no running counter, which loses its clock again at once, as a real Uno R4
  does; `until_reset` is a clock that runs again. On `esp32`, `pico` and
  `pico-w` the fault rehearses the HAL contract only, since their real ports
  cannot detect a lost clock. It does not model
  the firmware's `micros()`, which goes on moving, having no fake `Wire`
  timeout to serve. D13's status blinks are not modelled.
- **No image sets the CPU clock.** All of them, the linked SerialUSB one too,
  start at `cortex-m-rt`'s reset handler, which writes no clock register, and
  none links the core's `SystemInit`. The CPU runs on whatever the Arduino
  bootloader left at entry. The core's `variants/UNOWIFIR4` configuration
  (`bsp_clock_cfg.h`) is the high-speed on-chip oscillator (HOCO) at 48 MHz,
  undivided; that the bootloader, built from the same vendor package, leaves
  it so was assumed; since #24266 it is **checked at boot** (next item).
  The linked SerialUSB image tells the vendor code that value (#24262): the
  FSP keeps it in `SystemCoreClock`, which only `SystemInit` would fill, and
  computes the ADC's stabilisation delay, PWM periods and SPI bit rates from
  it, so at 0 none of them was right. `main` writes 48 MHz there before any
  vendor call, and the C++ bridge refuses to compile for another clock
  configuration. Writing the variable sets no clock. On a board, still to
  check: PWM frequency, SPI bit rate, and ADC readings straight after open
  against later ones.
- **The boot clock check** (#24266,
  `board_vm_uno_r4::boot_clock`). Every image that runs a program calls it
  before the clock is read or a peripheral configured (not the raw-blink,
  constructor or clock probes, which run none; the raw blink is what check 3
  times).
  It reads, and never writes, the selection: `SCKSCR.CKSEL` 0 = HOCO,
  `SCKDIVCR` `ICK` 0, `PCKA` 0 (SCI9, SPI), `PCKB` 1, `PCKC` 0 (ADC timing),
  `PCKD` 0 (PWM), `FCK` 1, `HOCOCR2.HCFRQ1` 4 = 48 MHz (the frequency in
  force) and `OFS1.HOCOFRQ1` 4 (the one reset loaded), and `HOCOUTCR` 00h,
  no user trim: the manual prohibits anything else while HOCO clocks USB
  (§8.2.23 p.152), and the measurement cannot see a trim. `LOCOUTCR` 00h too
  (§8.2.21 p.151): LOCO is the measurement's reference. This is what the
  core's `bsp_clock_cfg.h` configures and the images rely on the bootloader
  having left. It then counts `CYCCNT` over 328 ticks (about 10 ms) of AGT0
  clocked from LOCO, starting and ending on a tick edge. A LOCO the
  bootloader left stopped is started (`LOCOCR.LCSTP`, under `PRCR.PRC0`),
  given 1 ms to settle, and left running; only one that still does not tick
  is refused. AGT0 is borrowed (`boot_timer`, which follows the RA4M1
  hardware manual, R01UH0887EJ0110 Rev.1.10, and cites it rule by rule):
  mode registers are written only while `TSTART` and `TCSTF` are 0 (§23.4.3
  p.537), `TCK` only with `CKS` = 000b and followed by a count-source cycle
  (§23.2.6 p.520), the status flags are written 0 before the start (§23.4.3),
  nothing but `TCSTF` is touched until a start or stop arrives (§23.4.1
  p.536), and `MSTPD3` is 1 except while AGT0 is being accessed, the LOCO
  count carrying on (§23.4.10 p.538, §10.2.5 p.178). Every register the count
  depends on is written, since some resets keep them (§23.4.8 p.538). It is
  **never restarted**: a timer found running is left stopped, because its
  period is in a reload register that cannot be read (§23.2.1 p.516). Its
  mode, compare and module stop settings are put back; a timer found stopped
  also gets its counter value back (which becomes its reload value). Its
  status flags are left undefined by the mode changes, so a later user must
  write 0 to them first. A forced stop (`TSTOP`), used only if the status
  does not follow, sets the counter to 0xFFFF and clears no flag (§23.2.4
  pp.517-518). The accepted range is **39.3 to 59.9 MHz**: LOCO within +-15%
  and HOCO within +-2% (Table 48.22 pp.1340-1341, untrimmed, as required above) let a
  good board read 40.9 to 57.6 MHz, and the bounds widen that by 4%. `OFS1`
  is at 0x404 and its `HOCOFRQ1` 100b is 48 MHz (§6.2 pp.108-109). The
  measurement catches a wrong source or divider (8, 16, 24, 32 MHz) and a
  clock that does not run as selected. **It does not catch 64 MHz**: with
  LOCO at the top of its range, 37.6832 kHz, a 64 MHz CPU reads 55.7 MHz,
  inside the bounds. Only the selection read refuses that, and it has to be
  `HOCOCR2` (0x4001E000), which sets the HOCO's frequency and which software
  may change while HOCO is stopped (§8.2.10 p.142); `OFS1` is only what reset
  loaded into it. `OFS1` is still read as a cross-check, so a board whose
  software set 48 MHz over another `OFS1` value is refused too.
  **`OFS1` is advisory.** The frequency in force is `HOCOCR2`'s, and with
  boot swap set the `OFS1` that applies is the one at 0000 2404h, not the
  0x404 the check reads (§6.2.2 pp.108-109, which asks that both addresses
  hold the same value). The disagreement stays a refusal, failing closed,
  until check 10 on a real board decides whether the cross-check stays.
- **An unfit board.** A stopped LOCO or cycle counter, or any mismatch: a
  server still answers `HELLO`, and every `RUN` is `board_fault` with a
  `boot clock: ...` message. A wrong selection names the field, what was read
  and what was expected, for example
  `boot clock: SCKDIVCR.PCKD is 7, expected 0` (the first that differs, of
  `SCKSCR.CKSEL`, `ICK`, `PCKA`, `PCKB`, `PCKC`, `PCKD`, `FCK`,
  `HOCOCR2.HCFRQ1` and `OFS1.HOCOFRQ1`). If the two HOCO fields disagree the
  reason names both, for example
  `boot clock: HOCOCR2.HCFRQ1 is 5, expected 4 (OFS1.HOCOFRQ1 is 4)`.
  A user trim is `boot clock: HOCOUTCR trim is set, expected 00h` (or
  `LOCOUTCR`), without the value (255 of them), which the probe reports. An AGT0 found running,
  or in low-power mode, with its count source divided (`CKS` not 000b) is
  left untouched and reported as
  `boot clock: AGT0 is in use on a divided count source`: the check's waits
  are sized for undivided LOCO. The link may be dead at a wrong clock (the UART
  server's baud rate, above all), so every image that checks also blinks D13:
  five short flashes, then dark, every 2.5 s of the board's own time; steady
  means the cycle counter does not move. Images with no host do nothing but
  blink. **`HELLO` and `CAPS_REPORT` have no field for this state**, so a
  host learns it only from the refused `RUN`; adding one is a protocol change
  left for later. **Unverified on a board** (checks 10 and 11 below).
  **If the board shows that the bootloader leaves a different selection** (not
  implemented): the check stays exact, because the drivers' timing constants
  are fixed at compile time, and the firmware makes the selection true before
  checking it. It writes `SCKDIVCR` with the expected dividers under
  `PRCR.PRC0` (key A5h, §12 p.224), and the check that follows is the
  read-back. Every intermediate setting must satisfy the frequency limits and
  ratios of Table 8.2, and the value is read back before going on (§8.8.1
  pp.160-161). Reset leaves `SCKDIVCR` at 0x44044444 and `SCKSCR` at 0x01,
  MOCO (§8.2 pp.132-134), so a boot that accepts `RUN` shows the bootloader
  set both. A wrong *source*, or a
  wrong HOCO frequency, is not covered by this and stays a refusal.
- **The clock probe** (`uno-r4-clock-probe`). No VM and no check: it reads
  `SCKSCR`, `SCKDIVCR`, `OFS1`, `HOCOCR2`, `HOCOUTCR` and `LOCOUTCR` and repeats them
  for ever, as two lines (one would pass 64 bytes) at
  115200 baud on SCI9 (the port the USB bridge carries)
  and as blinks of D13 (`clock_report`: each hex digit as that many short
  flashes, 0 as one long one). A wrong PCLKA can garble the line; the blinks
  do not depend on the clock except for their speed.
- **C++ global constructors** (#24278). cortex-m-rt goes straight to `main`,
  so `Wire`, `Wire1` and `SPI` were never constructed, and the unplaced
  `.init_array` made the raw binary 512 MB. `board_vm_init_array.x` keeps the
  table in flash, every image calls
  `constructors::board_vm_run_constructors` first (before the boot clock
  check: these constructors only store pins and settings), and
  `image_layout` checks each linked image. The source tests that require the
  call read code, not comments, and cannot evaluate `cfg`; a call compiled
  out is caught by the linked check, which requires a call of the walker in
  the image. That hardware I2C and SPI now work
  is **unverified on a board** (checks 8 and 12 below).
- One owner per pin is the runtime's rule (BVM22): GPIO, PWM and a bus cannot
  hold the same pin.
- Each pin is driven through its own `PmnPFS` register
  (`board_vm_uno_r4::wifi_gpio`). `arduino-uno-r4-hal` 0.1.0 is not used:
  its GPIO reads the write-only `PCNTR3` and writes the read-only `PCNTR2`.
- D13's status blinks are skipped while a program has the pin open.

**Not yet checked on a board.** The check, on an Uno R4 WiFi running the
SerialUSB server:

1. **Every pin, D0 to D19.** With the pull-up and nothing connected it reads
   high; grounded it reads low; as an output its high and low are both seen by
   a neighbouring input wired to it; after close it is undriven (the
   neighbour's pull-up reads high).
2. **Refusals.** A write to an input, and a pull-down, are refused, and the
   board answers the next request.
3. **Clock, 48 MHz directly**, on **each image** (none sets the clock; see
   above). With a host, time a program that sleeps 10 000 ms and subtract the
   time of the same program sleeping 0 ms (the round trip). On a probe with
   no program to load, time its blink: the raw blink probe's period is 1 s,
   so time 100 periods. The sleep is 480 000 000 counted cycles; expect 10 s,
   **9.88 to 10.12 s**: 1% is the RA4M1's HOCO accuracy at 48 MHz
   (47.52 to 48.48 MHz for Ta -20 to 85 °C, VCC 1.8 to 5.5 V; hardware
   manual Table 48.22 p.1341), and the rest
   is 20 ms of host timing. For the blink probe's 100 periods the same window
   is **98.8 to 101.2 s**. **Record the measured figure, 480 / t MHz, for
   each image** (4800 / t for the 100 periods), not only pass or fail. A
   result just outside the window is recorded and investigated, not failed: a
   wrong clock source shows as a factor, not a percent or two (a `t` near 20 s
   means 24 MHz, near 60 s means 8 MHz). A run that faults means the counter
   does not run.
4. **D13.** Opened as an output and then as an input: no status blink while it
   is held, and blinks resume after close.
5. **No flash at open.** An active-low LED stays dark from open until the
   first write.
6. **Release** after `STOP`, after `RESET_VM` and after a faulted run: each
   leaves the pins undriven.
7. **Reuse.** A4/A5 as GPIO and then I2C; A0 as GPIO and then ADC; D3 as GPIO
   and then PWM.
8. **I2C.** A part on A4/A5 and one on the Qwiic connector each return their
   identity register, both buses in one session. With no part, a transaction
   fails and the board answers the next request.
9. **Stuck bus** (SDA held low, then SCL held low), on each bus: how long
   until the board answers, and whether a transaction works once the line is
   let go. This is item BT's measurement. `Wire` times this out after 100 ms
   by `micros()`, so the host's figure, less a working transaction's round
   trip, is also a check of 48 MHz independent of step 3's sleep: another
   code path, timed by the same counter. It is a coarse one, since host
   jitter is a few milliseconds.
10. **The boot clock check's assumptions** (#24266) are now cited from the
    manual (above). Left for the board: that AGT0 reads correctly straight
    after `MSTPD3` is cleared, which the check does before every counter read,
    and that the bootloader leaves `HOCOCR2.HCFRQ1` and `OFS1.HOCOFRQ1` both
    at 100b. If they differ on a good 48 MHz board, the cross-check refuses it
    and has to be reconsidered. Also whether the bootloader uses boot swap,
    which decides which `OFS1` applies.
11. **The boot clock check itself**: a normal boot accepts `RUN`, from a cold
    start and after a reset, and the measured frequency is recorded. A
    `boot clock:` refusal on a good board is recorded with its message.
    Flash `uno-r4-clock-probe` and record `SCKSCR`, `SCKDIVCR`, `OFS1`, `HOCOCR2`, `HOCOUTCR` and `LOCOUTCR`,
    from the serial line or the blinks, whether or not the check refuses: the
    dividers expected are the core's, not measured bootloader values. Check
    the fault blink's look once, by building with a wrong expectation.
12. **Constructors** (#24278): flash `uno-r4-constructor-probe` first; a slow
    blink (1 s period) means the table was walked, a fast one that it was not.
13. **AGT0 read tearing** (#24266): its 16-bit counter runs on LOCO,
    asynchronous to the CPU. The manual's usage notes (§23.4) give no rule
    either way, so read it in a tight loop on the board looking for a value out of
    sequence. A torn value could end the window early and make the measured
    figure wrong.

**As built (F2b).** `VirtualBoard::from_scenario` parses one statement a line
(`#` comments); the crate's `src/scenario.rs` tables every statement, key and
fault kind, and that table is the vocabulary.

- `board` comes first and once. An `i2c` part is declared before its faults;
  a pin may have faults without being wired.
- A physical value `a..b` is **uniform seeded noise within the range**, not a
  ramp: the line names no duration.
- A `script` part takes register reset values only; the expected-transaction
  script borrows its data and has no scenario form.
- Times are milliseconds from when the scenario is loaded, at most one day.
- Bounds: 16 KiB, 256 lines, 512 bytes a line, 16 presses a button, 8 faults
  a part or pin. A fault the part or pin cannot act out is refused, with the
  fault's own line.
- **What no program could reach is refused at load**, with the line: an I²C
  bus or a pin that the profile's own HAL will not open that way (`i2c` on
  `esp32`, `pico` and `pico-w`; bus 2 or pin 20 on `uno-r4-wifi`). The HAL is
  asked, so a scenario widens when a firmware does. A scenario that loads and can do nothing would read as a passing
  test; this fails by construction.
- An I²C address is 0x08 to 0x77, as the drivers take it (§5).

**As built (F2c).** `sim://`, in `board-vm` and `board-vm-session`, is the
virtual board.

- `sim://` is the `esp32` profile, `sim://<profile>` names one and
  `sim://<scenario text>` describes one. There is no file form. The connection
  label carries the profile's standing, "mirrors a firmware" or "unqualified
  profile".
- The default is `esp32` because the `uno-r4-wifi` profile cannot answer
  `CAPS_QUERY` until BVM22 3.4; it changes with `Sim.new`'s.
- A background run is answered `running` after its first slice, with that
  slice's events, as on a board. The main loop then turns
  `SLICES_PER_EXCHANGE` (4) slices before each later request, standing for
  link time, and `board-vm repl` turns it once every 500 ms of waiting. The
  run goes on until it halts or is stopped; the request's budget does not end
  it. Events are on the reply of the exchange in which they happened.
- Whether a loop advances runs is the profile's
  (`Profile::advances_background_runs`). `uno-r4-wifi` stands for the
  **SerialUSB server**, which polls whenever no frame is waiting and is the
  server whose capabilities the profile has; the Serial1 UART server never
  polls and has no profile. `esp32`, `pico` and `pico-w` have no server to
  stand for and advance too, although their firmware helpers do not poll yet
  (#24182): on this point they are kinder than any board today. **BVM28 E6**
  gives the ESP32 a real server; the `esp32` profile then mirrors that server,
  and `advances_background_runs` follows it.
- **BVM28 E1** (`claude/bvm-esp32-backend`) adds three associated slot types
  to `Esp32Backend`. The virtual `Backend` implements that trait, so whichever
  of the two branches merges second must add them.
- A module over 248 bytes is now refused on `sim://`, as on a board.
- The session keeps one board across reconnections.

### Faults from both sides

| From above (user code) | Expected |
| --- | --- |
| Misspelled option; `period=` for `period_ms=` | `config`, lists valid names; nothing sent |
| `above_c=3000` | `config`: outside the channel's range (§10) |
| An input pin with no `pull`; a PWM LED with no `brightness_permille`, or with 0; `brightness_permille` on a GPIO handle | `config`; nothing sent |
| An actuator's name, an unknown name or no name in a schedule; no `count`, or a count of 0 | `config`; nothing sent |
| `retry` on an actuator; a retry count of 0 or 6; a backoff of 10,000 | `config`; nothing sent |
| `threshold` on a `bool` channel or one §10 does not list; a `poll` whose `want` has a bit outside `mask` | `config`; nothing sent |
| A rule looped forever in the foreground | `config`; nothing sent |
| Bus 7, address 0x80, reserved pin, A4 as analog with I²C bus 0 claimed, one handle claimed twice | `config`; nothing sent |
| Sensor read or rule while an actuator is open, no `held_resources` | `unsupported_board` ("outputs are not held"); nothing sent |
| `scan()` while an actuator is claimed | `config`; nothing sent |
| `load="power"` on a board with no link-loss release | `config`; nothing sent |
| `safe="on"` with `load="power"` | `config`; nothing sent |
| Plain `skip` in a system with an actuator | `config`; nothing sent |
| A boolean, a string or a fraction for an integer option | `config`; nothing sent |
| A PWM brightness whose duty rounds to zero at the board's PWM resolution | `config`; nothing sent |
| `retry` on a user driver that has not declared its read idempotent | `config`; nothing sent |
| A user driver whose `idempotent` is `"false"`, `0` or anything but a boolean; `retry` on a subclass that overrides `read` and does not declare again | `config`; nothing sent |
| `led` (device or rule output) with no `load` | `config`, naming `indicator` and `power`; nothing sent |
| `i2c` on an unclaimed name; `raw on`, `asm` or a hex upload (`upload .. hex`, `upload_hex`) without raw authority; raw authority on any endpoint but a serial port or the private `sim://` | `config`; nothing sent |
| An unknown word or label in the user's own `asm`, under raw authority | `config`, never reported as a library defect; nothing sent |
| A module over the upload cap; `background` or `stored` | `rule_too_large`; `unsupported_board`; nothing sent |
| `read` before `open`, after `close` | `closed` |
| Sensor on an ESP32 | `unsupported_board` naming `i2c`; nothing sent |

| From below | Expected, then recovery |
| --- | --- |
| No device; NACK once at tick `k` | `board_refused`; earlier readings delivered; reopen, reads match |
| The same with an actuator, under each policy (**needs (a)**) | output recorded released, state `not_driven`, then safe or restored and reported in `tick.outputs` |
| A fault in a lone actuator's own module | state `not_driven`; nothing re-driven outside a system; next `set` works |
| A board fault (`0x0400`), including failed cleanup | `board_fault`; `RESET_VM` sent; actuators `not_driven` |
| A library defect (`internal`) with an output kept or held | `RESET_VM` sent before the handles close; the output history shows the pin released; `reset` is `ok` |
| The same, and `RESET_VM` fails | `internal` with `reset` `failed`; then `board_unsafe` for every operation, nothing sent |
| The same, and `RESET_VM` fails too | then `board_unsafe` for every operation, nothing sent; outputs `unknown`; message says power-cycle |
| BMP280, 0x00 or 0xFF chip id | `wrong_chip` |
| Blank calibration (all 0x00 or all 0xFF), or `dig_P1` of 0 | `calibration` at `open`; nothing read |
| A calibration that passed `open` and makes a pressure step wrap or the divisor zero | `reading_out_of_range` at `read`; no division by zero; no wrapped value returned; re-reads bounded by `retry` |
| An actuator's `close()` when the link has gone | the error reported; the device closed; last state `unknown` |
| `measuring` never clears | `not_ready` after exactly the bound |
| Out-of-range raw values; "no measurement" code | `reading_out_of_range`; `not_ready`; next sample normal |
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

| Driver | Features | Claims | Largest read |
| --- | --- | --- | --- |
| `bme280` | `i2c`, `time` | one I²C address | `26` bytes (calibration 0x88–0xA1) |
| `lsm6dsox` | `i2c`, `time` | one I²C address | `16` bytes (0x1E–0x2D) |
| `button` | `gpio` | one input pin | `0` |
| `led` | `gpio` on a GPIO handle, `pwm` on a PWM handle | one output pin | `0` |
| `analog` | `adc` | one analog pin | `0` |

A rule needs its devices' features and `time`. Every driver's limits are one
handle and a `bytes` value of at most 32.
The check is one Rust function used by every client: the needed bits are a
subset of the `HELLO_ACK` set (BVM22), pins and buses come from BVM22's host
tables, and constant pins are proven (never the computed-pin opt-in). The board
still checks at upload. The builder also holds each module to the effective
upload cap.

Repository capabilities (CLAUDE.md rules 17–20): the driver and fake crates
declare none. Each language package has a `required_capabilities.json`, `BUILD`
and `BUILD_windows`; transport, clock and sleeper are injected; no test patches
a module.

Session protocol additions for Lua and AWK: a `push_bytes:<hex>` word; the
bytecode offset on error lines; a trace option that echoes each module's CRC;
`claim i2c <name> <bus> <addr>` and then
`i2c <name> write <hex> read <n> [poll <reg> <mask> <want> <tries>]`;
verbs `device`, `read`, `set`, `output_state`, `system`, `tick`, `deploy` that run the Rust
drivers inside the session program; and `sim` verbs refused on other endpoints.
Python, Ruby and Elixir bind `board-vm-drivers` in their native extensions and
use their own transports.

**Bus operations act on grants; `asm` is the declared escape hatch.**

- The `i2c` verb acts only through a **claim**: the same sealed, single-claim
  handle for one bus and address that a device holds (rule 18). The line names
  a claim made earlier in the session, and the host refuses an address that is
  not claimed. An address a device holds cannot be claimed again.
- **Every verb that sends module bytes the caller supplied has whole-board
  authority**: such a module can address any pin or bus part, whatever has
  been claimed. That is `asm` (its words, `push_bytes` among them), and
  equally **`upload .. hex`**, the Lua client's `upload_hex`, and any verb
  added later that takes bytes or assembly from the caller. A hex module is
  the same authority as assembly with the assembler skipped. They all need
  an explicit board-level grant: the session program is opened with raw
  authority by whoever starts it, and the session then says `raw on`. The
  host refuses `raw on` in a session opened without it, and refuses each of
  those verbs before `raw on`.
  **Raw authority is granted only on a named list of endpoints**: a serial
  port (`serial://`, or `--port`), and `sim://`, the in-process board that is
  private to one session program and has one client. Every other endpoint is
  refused: TCP (localhost included), `ble://`, the Bluetooth classic endpoint
  scheme, a virtual board served to more than one client, an endpoint written
  with no scheme (today's parser reads a bare string as TCP), and any
  endpoint added later until it is added to the list. An endpoint the list
  does not name therefore fails closed.
  **The serial grant rests on an assumption the session cannot check.** A
  scheme says nothing about what is behind a serial path: a paired Bluetooth
  serial port (`/dev/cu.<name>`, `/dev/rfcomm0`, a COM port), a `socat` or
  `ser2net` pty and a shared bridge all open as serial ports, and the session
  does not try to detect them. Raw authority on `--port` or `serial://`
  assumes a locally attached, wired device used by this program alone.
  Whoever grants it asserts that, and must not grant it on a Bluetooth serial
  port, a network-backed pty or a shared bridge, although the session cannot
  tell. `raw on` is an explicit choice made again in each session, and it
  is recorded in the session log.
  This changes today's BVM04h `asm` and `upload .. hex`, so DOC1 covers it.
- **What the gate is, and is not.** The board protocol is unauthenticated
  (BVM01's trust model; BVM27, owner question 9): whoever can write to the
  board's link has full control of it. Claims and raw authority are checks
  inside one session program. They prevent accidents and are a second layer
  in front of the board. They are not an isolation boundary against anyone
  who can reach the endpoint, who can speak BVM01 to the board directly.
- Every module the session builds, raw or not, passes the same shared `admit`
  and upload cap before it is sent. **These check the module, not its target:**
  they say a board can run it, not that the user was granted the address or pin
  it touches. Only the claim does that.

## 8. Testing bar

Every package: line coverage at least **95%**, enforced by its own `BUILD` (no
new CI job); README; `CHANGELOG.d/`; literate comments; every example in a
README or this spec run against the virtual board (except the section that
waits for (a)); both fault tables of §6, except rows marked (a).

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
before the first language package. Its schema (`api.schema.json`) and checker
(`check_api.py`) sit beside it. Where this spec gives no name, unit or range,
the fixture does not invent one: it marks the value `open` and lists the
question in `open_items`, and no package may promise a value so marked.

**Conformance transcripts** cover what the language user sees, not only the
wire: constructor options → modules sent; fault scenario → error kind and
fields; operator input → output vectors; readings and derived values. Lua and
AWK observe modules through the CRC trace. Known answers come from sources
independent of the fake: the data sheet's worked example, `oracle.py`, and
hardware captures. One command regenerates them. Negative controls: a changed
calibration byte, a dropped transaction and a reordered one must fail.

**No second implementation.** Each language package's tests prove that it
adds none ([§1](#1-layers)). The conformance transcripts above are the means:
the same transcript, run through every language, must send **byte-identical
bus transactions** (the same modules, compared as bytes, or by the CRC trace
for Lua and AWK) and return **identical integers** from the Rust driver, for
every channel of every reading and for every error kind. A package that
computed a value itself, or built a transaction itself, would have to match
the Rust driver bit for bit on every vector to pass, and the negative
controls above (a changed calibration byte, a dropped or reordered
transaction) must fail in every language alike.

**User drivers.** Each language ships one worked driver for an MCP9808-class
temperature sensor, written only on the bus layer and tested against the
scripted part, to the same transcripts. It is the tutorial for writing one,
and it is the only kind of driver code a language package contains. It uses
the same Rust transaction builder as the built-in drivers, so its modules
are byte-identical across languages too.

**As built (D1).** `rust/board-vm-drivers`. Where it differs from the text
above, or fixes a choice the text left open:

- **A poll is two I²C transfers a try** (`i2c.write_u8` of the register, then
  `i2c.read_u8`), because the VM cannot take a byte out of a `bytes` value.
  The builder therefore plans 61 ms a try, not 31. Without a repeated start
  another controller could move the register pointer between the two. This is
  accepted for V2; the long-term fix is a register-read or byte-extract
  operation in the IR.
- **A transaction carries no bus or address.** The grant supplies them, so a
  driver cannot name a part it was not given. A grant is a host convention
  and not an isolation boundary (§7).
- A driver's `open` ends in its own `Opened` step, not `Done(Reading)`.
- A module that gives up returns the step's index as a `u8`.
- **What the executor raises is listed.** `board_reset` is in the exchange
  set, since any request can be answered `NoSession` or `StaleSession`;
  `closed` (a session that already ended) is in each sensor's `open`. A board
  whose upload cap is smaller than the driver's largest module is refused at
  `open` as `unsupported_board`, with nothing sent, so a driver operation
  never raises `rule_too_large`.
- **For the owner: a clock that goes wrong is `config`.** A negative,
  backwards or too-large time from the injected clock is a defect of a host
  service rather than a configuration mistake; it is listed as `config` on
  each sensor's `open` and `read` until the owner decides otherwise.
- **`STATUS_REG` bits 7:3 of the LSM6DSOX are always 0**; a byte with any set
  is `malformed_reading`.
- **`bme280` `open` can be `not_ready`**: a part still copying its
  non-volatile memory (`im_update`) after five tries. Trying again is safe.
- **LSM6DSOX `open`** resets the part (`SW_RESET`, 2 ms) before writing
  `CTRL3_C` = 0x44, `CTRL1_XL` and `CTRL2_G`, then sleeps 100 ms. The wait is
  kept although `read` now checks `STATUS_REG`: the status bits say that a
  sample exists, not that it has settled after turn-on (35 ms for the
  gyroscope, then a period of up to 38.5 ms). H1 confirms the figure.
- **A part lost in the middle of a burst reads as 0xFF from that byte on,
  with no error. This is detected only in part, and is a V2 limit.**
  - BME280: `malformed_reading` if the block is all 0xFF, if 0xF9 or 0xFC has
    a set bit in its low half (which covers a loss starting at or before
    0xFC), or if `adc_T`, `adc_P` or `adc_H` is all ones (a loss starting at
    0xFD). **A loss starting at 0xFE, the low byte of humidity, passes.** The
    all-ones rule also refuses a genuine `adc_H` of 0xFFFF, which the
    arithmetic alone would clamp to 100 %RH (one of the K1 vectors): it is a
    rule about the wire, not about the arithmetic.
  - LSM6DSOX: `malformed_reading` only if all fourteen output bytes are 0xFF.
    **A loss starting anywhere after 0x20 passes**, the lost words reading
    -1 (or a high byte of 0xFF).
- A BME280 that lost power has `ctrl_hum` back at 0: reads are `not_ready`
  until it is opened again.
- **`Sensor::close` keeps the address claimed** for the life of the session.
  The sensor owns its grant and opens again with it; there is no release, so
  a closed sensor's address cannot be handed to a second driver.
- `ResourcePlan` keeps its own copy of the board table, so a `Session` borrows
  nothing. On targets without atomic compare-and-swap (thumbv6m) the grant's
  brand is an `Rc`; the drivers are not meant to run there (§1).
- **Module sizes** (cap 248), pinned by a test: BME280 30, 92, 30, 40
  (`open`) and 92 (`read`); LSM6DSOX 30, 72 (`open`) and 96 (`read`).
- **What the tests are independent of.** The BME280 arithmetic is checked
  against an independent oracle (K1's `bme280_reference.py`) and the data
  sheet's floating-point formulas. `d1_transcripts.json` is a regression
  record made by this crate, **not an oracle**. Register addresses, bit
  positions and sensitivities are checked only against the F1 fake, which
  reads the same data sheets, until H1 runs on hardware.
- Not in D1: `scan`, the `level` and `sample` results and the pin devices
  (D2), retry, and `admit` (I1).

**As built (D2a): `button` and `led`.** In `rust/board-vm-drivers`.

- **No BVM22 change was needed.** An actuator's module runs reset-flagged with
  `keep_handles_after_run`, which the protocol, the device and the runtime
  already have. The executor's `BoardLink::run` takes the mode, `Release` or
  `Keep`.
- **What holds a kept output, and what releases it.** Released by the
  actuator's `close`, any later upload (`PROGRAM_BEGIN`, on today's firmware)
  or reset-flagged `RUN`, `RESET_VM`, `STOP`, a fault, a spent budget and a
  board reset. **Not** released by dropping the device or the session, by a
  new `HELLO`, or by the loss of the link.
- **One actuator, enforced by the session.** While one is open every other
  transaction on the board is `unsupported_board` before anything is sent,
  the pending `RESET_VM` after a refused run included. This holds even for a
  board that advertised `held_resources`, whose encoding is not specified.
- **A `power` load** needs the `link_loss_release` feature **and** a port
  marked `latch_before_direction` in the profile; otherwise `config` at
  `open`. No board has either.
- **The board table gains two fields:** `pwm_bits` (0 when not stated, and
  then a PWM lamp is `unsupported_board`) and `latch_before_direction`. With
  `adc_reference_mv` (D2b) they stay profile fields for now and move to
  `BoardTable` in BVM22 3.3.
  `board-vm-targets` records neither yet. Whether each port really latches
  before direction is **[N]** until H1.
- **`open` of an open actuator is `config`.** Re-opening is `close`, then
  `open`.
- **A failed `open` or `set` whose answer cannot be believed** (a value of the
  wrong type, or for `open` a bad clock) sends `RESET_VM`, so nothing is left
  lit behind an error.
- **`close`** drives off without keep, which releases the pin. On a session
  that has ended it sends nothing, raises `closed`, and leaves the state
  `unknown`. A second `close` does nothing. A `close` that fails while the
  session can still speak sends `RESET_VM`, so the pin is let go even though
  the lamp is closed; to try again, `open` and then `close`.
- **An error answer is not a release.** The board refuses some runs before it
  touches anything (a program it does not hold or will not admit), so a lamp
  lit by an earlier run stays lit. `not_driven` follows only a run **report**
  of `Faulted` or `BudgetExceeded`, or a `RESET_VM` that succeeded; on an
  error answer the library sends that `RESET_VM` itself.
- **Another board's session changes nothing.** Every `led` operation given a
  session whose plan did not issue the pin is `config`: nothing is sent, and
  neither the lamp's phase nor either board's reservation moves. The same
  happens if a plan is replaced under an open lamp.
- **`Session::release_all`** is the way out when the lamp object is gone (a
  binding collected it, a failure policy dropped it, the program is ending).
  It sends `RESET_VM`, ends the reservation, and every actuator opened before
  it is no longer open, its state `unknown`. It is `closed` on an ended
  session and `board_unsafe` if the reset fails.
- **Every `set` is reset-flagged**, so the pin is undriven in the gap between
  the release and the write. That is why a kept output alone cannot carry a
  power load, and why `load="power"` needs more than keep.
- **Error lists.** `led` `open`, `set` and `close`, `button` `open` and `bus`
  `transact` gained the kinds the table above now lists (`closed`, `config`,
  `malformed_reading`); `tests/pins.rs` raises each and no other.
- **`button`** opens the pin as claimed (`open` only checks that the board
  accepts it) and reads it in one module, with no settling sleep after the
  pull resistor is enabled; **[N]** until H1 for long wires.
- **These tests emulate the device.** The release rules above are written out
  by hand in the test link (`tests/support/mod.rs`); it is not
  `board-vm-device`. I1, on the virtual board, is the real check.
- **Module sizes:** button 16 (open) and 19 (read); LED 19 on GPIO; 16 (off)
  and 17 (a duty over 255) on PWM.

**As built (D2b): `analog`.**

- **One module for `open` and `read`** (`adc.read`, 15 bytes): `open` takes a
  sample and discards it, so a board that cannot read the pin says so then.
- **The reference** is the `reference_mv` option, else the board table's
  `adc_reference_mv` (a new profile field), else `config` at `open` with
  nothing sent. Both are held to 1..=5500. `board-vm-targets` records no
  reference yet, so today the option is needed.
- **The pin** must be claimed as analog; a pin without an ADC, a reserved pin
  or a line of a claimed bus is refused at the claim.
- **A railed converter is a reading** (0 or 65535), not an error.
- **`raw`** is the code, high byte first. `analog` `open` gained
  `malformed_reading`.

## 9. Work breakdown

**This breakdown is the plan, not a suggestion**: drivers are D1 and D2a–c,
in Rust, once; the language items (P1a–c, R1, E1, L1, A1) build only floors 3
and 4 over them and contain no driver ([§1](#1-layers)). In dependency order,
one pull request each; live status belongs in
GitHub issues. "Done" always includes §8's bar for the code touched. "BVM22
1–3" are its migration steps: language packages wait for them, because step 3
rewrites the same clients and deletes what they would otherwise have used.

| # | Item | Needs | Done when |
| --- | --- | --- | --- |
| BT | Bounded I²C bus timeout or watchdog recovery in the Uno R4 firmware (**V1 gate**, not D6) | BVM22 1 | On a board with SDA or SCL held low, the board answers or resets within a stated bound, releases its outputs, and serves again |
| H0 | Chip-id read on the Uno R4 by `upload .. hex` (a raw upload: once F3 lands it needs raw authority) | BT; board; a sensor for the positive case | The id, or the missing-device error, recorded as evidence |
| K1 | API contract fixture, including `schedule`, the tick, the actuator state shape and `load` (required on every actuator, `led` included; no default) | — | Fixture and its schema checked in |
| F1 | Fake peripherals: `FakeBus`, parts, scripted part, `FaultPlan`, three-state outputs and release record | — | Register-level tests; seeds repeat; each fault fires and clears; each release is recorded; an output opened and not yet written is undriven, so an active-low load shows no on level before its first write, on a GPIO and on a PWM pin alike |
| D1 | Drivers: transaction builder, grants, BVM18 resource plan, upload cap, `bme280`, `lsm6dsox` (parallel with F1) | K1, BVM22 2 | Known answers pass; sensor failures typed; every module's size asserted within the cap |
| D2a | `button`, `led` (actuator modules run with keep) | D1 | Unit and fault tests; size asserted |
| D2b | `analog` | D1 | Unit and fault tests; size asserted |
| D2c | Rule compiler and foreground `deploy` | D2a, D2b, BVM22 3 | Each V1 rule builds, validates and is within the cap; oversize, unsupported, background and stored refused; ejectable rules proven under `Shipping` |
| F2 | Virtual board: backend adapters, scenario parser, `sim://`, Elixir NIF | F1, BVM22 1 merged, including its security round (both change the Uno firmware crates) | Elixir tests keep their meaning; values return; old `SimHal` gone; error mapping shared with firmware; stuck bus is silent; a 249-byte module fails as on a board |
| I1 | Integration: drivers and rules against the virtual board; `admit` wired in | F2, D1, D2c | D1's transcripts and each V1 rule run end to end; an actuator stays on after its module halts |
| DOC1 | Update BVM04h (also the `output_state` verb), BVM04, BVM14 (latch before direction in the port contract, for `gpio.write` and `pwm.write`), BVM18, BVM20 (ejected native code latches before direction), BVM22 (the `held_resources` bit), BVM24 (it still says `FakeBus` implements BVM22's HAL traits), BVM27 (the program cache: BVM27 1.7, on branch `claude/bvm-spec-amend`) | — | Specs agree before code |
| F3 | Session: `push_bytes`, offset, CRC trace, `i2c` verb | DOC1, F2, BVM22 3 | A transfer runs from AWK and Lua against `sim://`; every session-built module passes `admit` and the cap, with a refused case for each path; an unclaimed `i2c` name, `asm` without raw authority, **`upload .. hex` and `upload_hex` without raw authority**, and raw authority on every endpoint but a serial port and the private `sim://` (TCP, `ble://`, the Bluetooth classic scheme, a shared virtual board, an unrecognised scheme, and **an endpoint with no scheme**) are refused; `raw on` is logged |
| PT1 | Pico I²C, ADC, PWM ports (parallel) | F2, BVM22 3 | BVM14 qualification, including BT's stuck-bus check |
| PT2 | ESP32 I²C, ADC, PWM ports (parallel) | F2, BVM22 3 | BVM14 qualification, including BT's stuck-bus check |
| S1 | Session device, system and deploy verbs | F3, I1 | Each verb and error kind over the line protocol; end of input drives safe states and closes |
| Z1 | Fuzz the scenario parser and session verbs | F2, S1 | No crash; bounded memory and time |
| P1a | Python: bus handles, devices, user driver | I1, D2b, K1 | Contract and transcripts pass |
| P1b | Python: scheduler, operators, failure policy | P1a | Both fault tables, except rows marked (a) |
| P1c | Python: rules and examples (§2, threshold alarm) | P1b, D2c | Examples run in tests, none needing (a) |
| N1 | Native packaging (wheels, gems, precompiled NIF) | P1a | A clean-machine install runs an example |
| R1 | Ruby package and examples | P1c | As P1a–c |
| E1 | Elixir package and examples | P1c | Plus restart with backoff and intensity |
| L1 | Lua package and examples | S1, P1c | As P1a–c |
| A1 | AWK library and examples | S1, P1c | As P1a–c; `tests/lint.awk` clean |
| T1 | Tutorials and wiring docs | P1c | A new user can wire and run §2 from them |
| H1 | Hardware runs: readings, the NACK path, latency per transport, bus transcripts | BT, sensors (#24177) | Evidence recorded; differences fixed in the fakes |
| HR | Held resources in the VM and fakes; actuators beside other devices; IMU-driven LED; the fault rows marked (a) | **(a) approved** (with a link-loss release for harmful actuators), DOC1, I1, P1c | The "after (a)" example runs in all five languages |

Not scheduled until approved: (a) and HR, the program cache (BVM27), typed
errors (D6), D1–D5, D7, `pwm.write_us`, reset detection in firmware, running a
stored program.

## 10. Channels and options

Data sheets read for this section: Bosch **BST-BME280-DS001-23**, revision
1.23; ST **DS12814 Rev 4** (LSM6DSOX). The drivers check them again when they
are written (§1).

Every division rounds **toward minus infinity**, for negative values too, like
`moving_average` ([floor division](#device-reading-and-kinds)). Where the
integer is not exact, the raw bytes in the Reading are.

| Device | Channel | Unit | Scale | Range | The integer is |
| --- | --- | --- | --- | --- | --- |
| `bme280` | `temperature` | `degC` | `100` | `-4000`..`8500` | the data sheet's `T`, which is already in 0.01 °C |
| `bme280` | `pressure` | `Pa` | `1` | `30000`..`110000` | the 32-bit form's `P`, which is already in Pa |
| `bme280` | `humidity` | `percentRH` | `1000` | `0`..`100000` | `floor(H × 1000 / 1024)`. `H` is the data sheet's Q22.10 value (1024 per %RH). The data sheet's own formula clamps it to 0..102,400, so the product fits 32 bits and humidity is never out of range |
| `lsm6dsox` | `accel_x` | `g` | `1000` | `-15991`..`15990` | `floor(raw × 61 × k / 1000)`, `k = accel_range_g / 2`: 0.061 mg per LSB at ±2 g, doubling with the range |
| `lsm6dsox` | `accel_y` | `g` | `1000` | `-15991`..`15990` | as `accel_x` |
| `lsm6dsox` | `accel_z` | `g` | `1000` | `-15991`..`15990` | as `accel_x` |
| `lsm6dsox` | `gyro_x` | `dps` | `1000` | `-2293760`..`2293690` | `floor(raw × 35 × m / 8)`, `m = gyro_range_dps / 125`: 4.375 mdps per LSB at ±125 dps, doubling with the range |
| `lsm6dsox` | `gyro_y` | `dps` | `1000` | `-2293760`..`2293690` | as `gyro_x` |
| `lsm6dsox` | `gyro_z` | `dps` | `1000` | `-2293760`..`2293690` | as `gyro_x` |
| `lsm6dsox` | `die_temperature` | `degC` | `100` | `-10300`..`15299` | `2500 + floor(raw × 100 / 256)`: 256 LSB per °C, zero at 25 °C |
| `button` | `pressed` | `bool` | `1` | `0`..`1` | 1 when the level read is the `active` one |
| `analog` | `sample` | `raw` | `1` | `0`..`65535` | what `adc.read` returns, scaled to 16 bits by the board |
| `analog` | `voltage` | `mV` | `1` | `0`..`5500` | `floor(sample × reference_mv / 65535)`, so the top code reads the reference |

`raw` above is the part's signed 16-bit word, low byte first. The BME280
ranges are its operating range (−40 to 85 °C, 300 to 1100 hPa, 0 to 100 %RH):
a temperature or pressure outside it is `reading_out_of_range`, not clamped.
Humidity is the exception, because the data sheet's formula clamps it to 0
and 100 %RH itself; the driver keeps that clamp and so never reports a
humidity out of range. The other ranges are the arithmetic's extremes at the
widest setting, and those drivers never raise `reading_out_of_range`.

The pressure is the data sheet's **32-bit form**, for two reasons: it is the
form BVM24's `sensor-log` and its oracle use, so a host reading and a
benchmark reading of the same bytes are the same integer; and it is the form
that can later run on the board, whose VM has no 64-bit values (BVM24 D1 to
D4). Its cost is accuracy, about 1 Pa in the data sheet's words. Open
question 20 asks whether that is the right trade.

### BME280 arithmetic

The data sheet's code is C with 32-bit variables. With a real part's
calibration nothing in it overflows. With a blank or corrupted calibration, or
an absurd raw count, a signed step would overflow (undefined in C) and an
unsigned step would **wrap silently into a believable pressure**. So:

- **Compute exactly, in integers of at least 64 bits.** No step below can
  exceed 64 bits. `>>` is floor division by a power of two, `<<` is
  multiplication.
- **`open` checks the calibration block, and `calibration` is raised only
  there.** It is `calibration` when a value does not fit its register, when
  the block is blank (every byte 0x00, or every byte 0xFF), or when `dig_P1`
  is 0, which makes the pressure divisor zero for every reading. **Each of the
  two calibration reads (0x88 and 0xE1) is a block of its own** and is checked
  for blankness on its own: a part that loses power between them answers
  zeros for the second while it starts up, and with a good first block every
  later humidity would be 0 with no error. A driver
  that is handed a calibration instead of reading one makes the same check
  first.
- **After every operation of a `read`, the value must fit the type the data
  sheet's code gives it there**: signed 32-bit everywhere, except the pressure
  steps marked *unsigned* below, which must lie in 0..2^32 − 1. A value that
  does not fit is **`reading_out_of_range`**, like a result outside the
  table's range: the calibration passed its check at `open`, so what cannot
  be computed is this reading. The raw bytes are attached. An extreme raw
  count from a healthy part trips it too, and a second read can cure that,
  which is why the kind is one `retry` re-reads. A calibration that passed
  `open` and still makes every reading wrap fails every re-read the same
  way, within the retry bound.
- **Then the range**: a temperature or pressure that was computed but lies
  outside the table's range is also `reading_out_of_range`.
- Order: a skipped measurement first (raw 0x80000 for temperature or pressure,
  0x8000 for humidity: `not_ready`); then temperature, pressure, humidity,
  each with its arithmetic and then its range.

The 32-bit pressure form, with `var1` and `var2` as the data sheet computes
them from `t_fine` and the `dig_P` values (all signed steps):

```text
d = var1                       must be > 0, else reading_out_of_range
                               (0 is the data sheet's "avoid division by zero")
p = (1048576 − adc_P) − (var2 >> 12)       unsigned: 0 <= p <= 2^32 − 1
p = p × 3125                               unsigned
p = (p × 2) / d   if p < 2^31              unsigned; / floors
    (p / d) × 2   otherwise                unsigned
var1 = (dig_P9 × (((p >> 3) × (p >> 3)) >> 13)) >> 12
                               (p >> 3)² is unsigned; the rest signed
var2 = ((p >> 2) × dig_P8) >> 13           signed
P = p + ((var1 + var2 + dig_P7) >> 4)      p must fit signed here;
                                           P is unsigned
```

`bme280_reference.py`, beside the API fixture, is these rules in Python, and
`bme280_vectors.json` holds its vectors: the data sheet's worked example,
readings a real part gives (cross-checked against the data sheet's
floating-point formulas), the range and skip cases, and **hostile
calibrations**: blank (`calibration`, as `open` would say), every value at
its extreme, a zero divisor, and inputs that make each unsigned step wrap in
C (`reading_out_of_range`). The Rust driver and BVM24's oracle
must give the same integers and the same error kinds.

**`bme280_reference.py` is a test oracle, never an implementation.** It
exists to check the one Rust driver against the data sheet's arithmetic. It
is not shipped, and no language package may import it, copy it or compute a
reading with it: the Python package gets its readings from the Rust driver
like every other ([§1](#1-layers)).

| Device | Option | Unit | Values | Required |
| --- | --- | --- | --- | --- |
| `lsm6dsox` | `accel_range_g` | `g` | `2`, `4`, `8`, `16` | yes |
| `lsm6dsox` | `gyro_range_dps` | `dps` | `125`, `250`, `500`, `1000`, `2000` | yes |
| `lsm6dsox` | `rate_hz` | `Hz` | `26`, `52`, `104`, `208` | yes |
| `button` | `active` | none | `high`, `low` | yes |
| `led` | `active` | none | `high`, `low` | yes |
| `led` | `load` | none | `indicator`, `power` | yes |
| `led` | `safe` | none | `off`, `on` | yes |
| `led` | `brightness_permille` | `permille` | `1`..`1000` | on a PWM handle |
| `analog` | `reference_mv` | `mV` | `1`..`5500` | unless the board's table gives it |

`bme280` has no options: V1 runs it one way (forced mode, oversampling ×1, as
BVM24's `sensor-log`). The three `lsm6dsox` options have no defaults, because
each changes a number. `rate_hz` sets the accelerometer and the gyroscope
alike. It offers only the rates the data sheet names the same way throughout:
12.5 Hz is not an integer, and the faster ones appear both as 416 and 417,
1666 and 1667, and so on. The link reads far fewer than 208 samples a second,
so nothing is lost (open question 21). 5,500 mV is the most a 5 V board's
analog supply may be.

The other numeric limits, gathered so that one table can be checked:

| Limit | Range | Where |
| --- | --- | --- |
| `handle` `bus` | `0`..`255` | §1, narrowed by the board's table |
| `handle` `pin` | `0`..`255` | §1, narrowed by the board's table |
| `handle` `address` | `8`..`119` | §1 |
| `retry` `count` | `1`..`5` | §1 |
| `retry` `backoff_ms` | `0`..`9999` | §1 |
| `system` `clock_check_ms` | `1000`..`3600000` | §5; default `10000` |
| `clock` `sleep_ms` | `0`..`86400000` | §1 |
| `moving_average` `n` | `1`..`64` | §1 |
| `debounce` `samples` | `2`..`255` | §3 |
| `above_raw` `raw` | `0`..`65535` | §3 |
| `below_raw` `raw` | `0`..`65535` | §3 |
| `loop` `pause_ms` | `0`..`65535` | §3 |
| `loop` `times` | `1`..`65535` | §3 |

## Open questions for the owner

Each has a recommendation where there is one. Question 1 is decided; the
rest are open.

1. **Drivers written once in Rust? Decided, 2026-12-28: yes.** The owner:
   "We should definitely do one implementation for sensors and then expose it
   via idiomatic implementations in each language." Floors 1 and 2 are
   written once, in Rust; floors 3 and 4 are idiomatic in each language, as
   thin layers over that one implementation ([§1](#1-layers)). The
   conditions the recommendation named stand as requirements: the bus
   transaction is identical in all five languages, there is a scripted fake
   part, and each language has a worked driver of its own.
2. **BVM24 D6 first?** Typed bus errors, with the runtime error kind in the
   error payload and a real Uno bus timeout. Recommendation: yes; then D5
   before D1–D4.
3. **Servo.** Recommendation: out of V1; `pwm.write_us(pin, pulse_us,
   period_us)` as its own BVM02/BVM22 change, which depends on question 6.
4. **Reset detection.** Recommendation: yes; the board refuses `PROGRAM_BEGIN`
   and `RUN` until it has seen a `HELLO` since boot, with a distinct error.
   BVM27 specifies exactly this (`NoSession`, `0x0007`, and a boot nonce in
   `RUN_STATUS`), and §5 maps it; the question is answered if BVM27 is
   approved.
5. **ESP32 and Pico bus ports?** Recommendation: yes, in parallel after F2.
6. **Held outputs.** Approve session-held resources (a)? Recommendation: yes;
   without it an actuator cannot share a board with a sensor once BVM22 lands.
   For any actuator that can cause harm, approve it only together with a
   link-loss release (question 8).
7. **Program cache.** Approve several RAM slots (b), specified in BVM27?
   Recommendation: yes, after measuring its RAM cost on the Uno R4.
8. **Link-loss release (deadman).** Should the board release outputs when the
   link goes quiet? Recommendation: yes. It is a precondition for held
   resources with any actuator that can cause harm; until it exists, link loss
   leaves outputs held, with or without (a).
9. **Tethered sensing.** Is a system that stops when the host is unplugged
   acceptable as V1's headline?
10. **Lua: session or native?** `lua/board_vm_native` exists. Recommendation:
    the session program, sharing one path with AWK.
11. **Other clients.** Are TypeScript, Go, Java, C# and C rightly out of scope?
12. **Faults and held outputs.** Should a fault in a program that holds nothing
    (a failed sensor read) release held resources? Recommendation: yes, fail
    safe, with the library restoring only if the user's policy says so.
13. **Stored programs.** Should something run them (at boot or on command)? Not
    needed for V1; standalone use today is ejection.
14. **A duty set from the host.** Should `set` take a brightness while the
    program runs? Today `brightness_permille` is fixed at construction
    ([PWM LEDs](#pwm-leds)). Recommendation: not in V1; decide it together
    with question 3, since a servo is the same question with a pulse width,
    and after the program cache (7), which removes the undriven gap between
    two duties.
15. **The I²C operation bound.** Two figures, both **per transfer** (one
    write, one read, or one write-then-read), not per transaction.
    Recommendation: item BT gives the firmware a bus timeout of **25 ms**,
    and the builder plans **30 ms**, the timeout plus 5 ms for the call
    around it. H1's measurements confirm or change both. Until this is
    answered the fixture carries 30 as a proposal only.
16. **`safe="on"`.** Should a safe state of "on" exist at all? Recommendation:
    yes, but only with `load="indicator"`; with `load="power"` it is
    `config`. `safe` is the level driven while the device is open; a release
    always ends undriven, so "on" could not be kept for a load that matters.
17. **`on_error` defaulting to `stop`.** `load` and `safe` have no default;
    should `on_error`? Recommendation: keep the default. `stop` is the one
    policy valid with and without actuators, it drives the safe states, and
    every other policy still has to be named.
18. **`internal` resets the board before it closes every handle: confirm or
    revert.** §5 now has the library send one best-effort `RESET_VM` after a
    library defect, as after `board_fault`, report both outcomes, and treat a
    failed reset as `board_unsafe`. It was adopted without waiting because it
    is the safe direction: the alternative leaves a kept output driven while
    the user sees `closed`. The cost is one frame sent by a library that has
    just found a defect in itself. Confirm, or revert to "send nothing".
19. **What `retry` re-reads.** `board_refused`, `not_ready`,
    `malformed_reading`, `reading_out_of_range`. `board_refused` covers a
    NACK, a timeout and a bad pin alike until D6, so retrying it also retries
    causes a retry cannot cure, each at the cost of a `RESET_VM`.
    Recommendation: keep it in the set (a NACK is the commonest transient),
    bounded as now by `count` and the 10,000 ms total, and narrow it to the
    transient causes when D6 can tell them apart.
20. **The 32-bit pressure form.** About 1 Pa less accurate than the 64-bit
    form, in exchange for the same integers as BVM24 and a form the VM can
    run later. Recommendation: keep it for V1; the raw bytes are in every
    Reading for anyone who wants the 64-bit result.
21. **`rate_hz` limited to 26, 52, 104, 208.** The faster rates are left out
    because the data sheet names them two ways and the link cannot read them.
    Recommendation: keep the four; add the rest, under the names of the
    `CTRL1_XL` table, when D5 (on-board sampling) gives them a use.

Also open, with no decision needed yet: **`ProgramNotLoaded` has no `store`
row in the board code table.** BVM27 lets `STORE_PROGRAM` answer it too, but
nothing in this design sends `STORE_PROGRAM` in V1. The row is added, with
its kind, by the first change that uses `STORE_PROGRAM` (stored deploy).
