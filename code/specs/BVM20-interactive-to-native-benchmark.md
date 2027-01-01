# BVM20 — Interactive-to-native benchmark

**Status:** experiment protocol, run on three boards. ESP32 DevKit V1 is the
reference board (see [BVM14](BVM14-board-port-contract-and-qualification.md));
the Arduino Uno R4 WiFi and the Raspberry Pi Pico are the other two.
**Depends on:** the locals and `u32` operations in
[BVM02](BVM02-board-vm-bytecode-ir.md#locals-and-unsigned-integer-operations).
**Extended by:** [BVM24](BVM24-bus-sensor-and-interrupt-workloads.md), the
same experiment with I²C and SPI sensors, an ADC loop and pin-edge latency
(proposed).

## Question

Board VM's claim is a workflow: develop a hardware program interactively
against a live VM on the board, then *eject* the same program into firmware you
can ship. This experiment asks three things about that workflow, on three
boards with different CPUs, clocks and memory sizes:

1. **Interactivity.** How long does one edit-and-observe iteration take live,
   compared with rebuilding and reflashing firmware?
2. **Fidelity.** Does the ejected firmware do exactly what the live program
   did? Fidelity means the same ordered GPIO effects and the same result.
3. **Cost.** What does each deployment mode cost in execution time, flash and
   RAM, and where does that cost come from?

## Deployment modes

There is one Board VM: the `board-vm-runtime` interpreter. The experiment
deploys that same interpreter in two places, and compares it with code that
has no interpreter at all:

* **Live VM** — the interpreter is resident in firmware and the module arrives
  over the link at runtime. This build also links the protocol endpoint.
* **Embedded VM** — the same interpreter, with the module bytes compiled into
  the image at build time and run at boot. No protocol endpoint.
* **Native ejection** — the module is translated to C and compiled; no VM is
  linked.

| Mode | What runs on the board | How it is produced |
| --- | --- | --- |
| Live VM | Protocol endpoint + runtime; the host uploads the module and sends RUN | `bvm-bench collect … live` over the board's serial link |
| Embedded VM | Runtime + the exact module bytes compiled into the image; no protocol | `bench eject --embedded` |
| Native ejection | C function generated from the module, no VM | `bench eject --native` (`board-vm-eject` `native_c`) |
| Hand-written C | A C function a developer would write for the same behaviour | checked-in reference, not generated |

The hand-written build is a yardstick for ejection quality, not a deployment
mode a user would choose.

Every mode calls the same C hook functions for GPIO and time
(`bvm_hook_gpio_open`, `_write`, `_read`, `_close`, `bvm_hook_sleep_ms`,
`bvm_hook_now_ms`). The hooks record each effect with the board's cycle
counter. Instrumentation cost is therefore the same per effect in every mode,
and the trace format is shared.

## Boards

| Board | CPU | Clock | RAM | Cycle counter |
| --- | --- | --- | --- | --- |
| ESP32 DevKit V1 | Xtensa LX6 | 240 MHz | 320 KB usable | CCOUNT |
| Arduino Uno R4 WiFi | Renesas RA4M1 (Cortex-M4F) | 48 MHz | 32 KB | DWT CYCCNT |
| Raspberry Pi Pico | RP2040 (Cortex-M0+) | 125 MHz | 264 KB | SysTick, extended to 32 bits by counting its wraps |

The hooks, the trace, the wire format and the run loop are one C file
compiled for every board. Each board supplies only a small port: the cycle
counter, three pin functions, delay and millisecond clock, serial, reset,
bootloader entry, a panic stop and a line of board facts. Every board runs byte-identical
modules and the same ejected C.

A port must refuse a pin mode its hardware cannot provide; it must not
substitute another one (a floating input for a missing pull-down, say). The
hook records the refusal and the open fails, as it would on the VM.

## Workloads

All workloads use pin 2 as output. `mix` also reads pin 4, configured as an
input with its pull-up enabled and nothing attached, so every read is HIGH.
That keeps the expected trace deterministic. The numbers are the same on every
board: GPIO2 and GPIO4 on the ESP32 (GPIO2 is the DevKit's blue LED) and the
Pico, D2 and D4 on the Uno R4 WiFi.

| Name | Shape | What it isolates |
| --- | --- | --- |
| `mix` | 256 iterations: read GPIO4, update a 32-bit state with multiply/add/xor-shift, write the state's top bit to GPIO2. Returns the final state. | Interpretation cost of arithmetic and control flow |
| `toggle` | 500 alternating writes to pin 2 in a counted loop, no delays (1,000 in the ESP32 pilot; halved so the largest trace fits beside the live endpoint in the Uno R4 WiFi's 32 KB of RAM) | Per-effect dispatch cost |
| `pulse` | Five HIGH/LOW pulses with fixed delays summing to 1,500 ms | Whether interpretation matters when the program mostly waits |

## Oracles

* An independent Python model (`oracle.py`) computes each workload's expected
  effect sequence and return value without using any Board VM code.
* The host runs each module on the Rust runtime with a recording fake HAL;
  its trace must equal the oracle before anything is flashed.
* Every device trial must reproduce the oracle trace exactly (kind, pin,
  level, delay argument) and the return value. A trial that does not match is
  recorded as a failure, never dropped.
* Every text chunk the board sends ends with the 32-bit FNV-1a hash of its
  bytes. A trial whose chunk fails the hash is counted as corrupt in transit,
  apart from oracle mismatches, and is excluded from fidelity and timing: a
  lost digit in a timestamp would otherwise pass as a measurement.

## Measurements

* **Effect region:** cycles from entry of the first hook call to exit of the
  last hook call in a run, converted at the CPU clock the board reports at
  boot. It is identical in definition across modes and boards.
* **Effect gap:** cycles from one hook's exit to the next hook's entry; the
  median per trial. It is the work done between two effects, in cycles, so it
  compares across boards with different clocks.
* **Call region:** cycles around the whole run call on the device. For live
  runs this starts when the RUN frame is handed to the device and ends when
  the report is encoded, so it includes per-run validation and protocol work.
* **Transition gap:** for `pulse`, cycles from a sleep hook's return to the
  next write hook's entry.
* **Footprint:** application image bytes and static RAM, from the linked
  image's section sizes, for every image a run flashes.
* **Stack:** on boards whose stack is small (the Uno R4 WiFi's main stack is
  1 KB and nothing traps an overflow), the deepest stack use, measured by
  painting the stack at boot and reported with the board facts. A run whose
  stack ever went past its limit is invalid. The Uno R4 WiFi runs the bench
  on its own painted 2 KB stack, since the live VM needed more than the 1 KB
  main stack; the main stack is still painted and reported.
* **Slice turns (added for [BVM27](BVM27-live-control.md)).** With live
  control, a live run is executed in slices and the board looks at its
  transport between them, in foreground as well as background. The live
  mode's call region therefore includes the slice turns of the run, which
  the earlier live numbers did not have. Three consequences:
  results taken **before and after** that change are reported separately
  and never mixed in one table (the change alters the loop's machine code,
  so no earlier table is quoted across it); the **lap-time distribution**
  of `toggle` is recorded, and jitter (interquartile range, minimum and
  maximum of the effect gap) is reported beside every median, since a turn
  lands in some gaps and not others; and the embedded and native modes are
  unaffected unless built with a stop source or stop points, which is then
  stated with the result.
* **Iteration latency:** host wall-clock time from "parameter edited" to
  "result reported by the board" for ten distinct edits per mode. Live: build
  module, upload, run. Embedded/native: build module, eject, compile, flash,
  reboot, run. Compiles are incremental after a warm-up build.

Each timing cell is 30 trials in one boot session unless stated. We report
median, interquartile range, minimum and maximum. Everything the board sent,
including failures, is kept unfiltered in the run directory, with the source
commit and the list of uncommitted files recorded when the run starts, and
the run's status (complete, or failed and why) when it stops.

The analysis reports a run as complete only when every mode and workload has
every trial, intact and matching the oracle; the run finished; the source
tree was clean at the start; no stack reached its limit; and every iteration
edit was correct. Otherwise it lists each problem and exits with an error.
Only complete runs are reported as results.

The ESP32 pilot run (2026-12-27) used 1,000 toggles and an earlier version
of the instrumentation, so its numbers are reported separately and not mixed
with later runs.

## Evidence classes

Results are labelled with exactly one of:

* **simulated** — host runs with fake HALs (oracle agreement, ejector tests);
* **device-instrumented** — a board measuring itself with its cycle counter;
* **physically observed** — an operator or an external instrument.

Each board's runs use one unit and device-instrumented timing only.
Claims about electrical edge timing, unit-to-unit variation and energy need
additional units and an external logic analyzer. Those results must be
labelled separately when added.

## Native ejection admission (`native_c`)

The ejector accepts a validated BVM1 module only when it can prove, by forward
abstract interpretation over the control-flow graph:

* every program point has one static stack depth and one abstract type per
  stack slot and local, and every merge agrees on them;
* integer operations, conditions and capability arguments receive the types
  the runtime requires, so the VM could not raise `TypeMismatch`;
* every `gpio.open` takes a constant pin and mode; the set of open handles
  is part of the merged state, so a loop may open and close a pin each
  iteration but cannot leak one; each handle is used only while open, one pin
  is open at most once, no more handles are open than the VM's handle table
  holds, and all handles are closed at every `HALT`, `RETURN_TOP` and fall-off
  end;
* integer constants that differ between merging paths widen to "some integer
  of that width", and different widths widen to "some unsigned integer",
  which arithmetic accepts but a `u16` argument or a typed return refuses;
* only the capabilities `gpio.open/write/read/close`, `time.sleep_ms` and
  `time.now_ms` are called.

Anything else is refused with a reason and no output. Stack slots and locals
become C `uint32_t` variables (booleans are 0/1), handles become their constant
pin, and jumps become `goto` labels, so the C compiler register-allocates the
program. A hook error ends the function with a fault result, as the VM faults.

The ejected function has no instruction budget. The VM's budget is a
development-time guard, so a native image must terminate on its own. The
benchmark workloads are finite, and the oracle checks their termination.

### Ejected native code latches before direction

Added for BVM26. The port contract requires that the first drive of a pin
latches before direction (BVM14): `gpio.open` in output mode leaves the pin
undriven, and the first `gpio.write` sets the output latch and only then
enables the driver. Ejected native code is held to the same rule: it makes
the same calls in the same order as the interpreted module, and the
generated C sets the latch or the duty before the direction. An ejected
program that glitches where the interpreted one does not is a defect of the
ejector.

How that is met, and what is true today:

- The generated C does not touch a pin register. It calls
  `bvm_hook_gpio_open` and `bvm_hook_gpio_write` in the module's order, so
  the rule falls on the hooks a firmware supplies, which are port code and
  under the port contract.
- The bench hooks do not yet follow it: `bvm_hook_gpio_open` calls the
  port's `port_pin_mode`, which sets the pin to an output at the open
  (`pinMode` on the ESP32 and the Uno R4). No result here depends on the
  pin's level between the open and the first write, but the hooks change
  with the ports.
- The change moves work from the open hook to the first write hook. That
  alters the machine code between two effects, so the tables are measured
  again and none is quoted across it.
- "Or the duty" is for `pwm.write`, which the ejector does not admit today
  (the last rule above); when it does, the first write loads the duty and
  then connects the timer to the pin.
- The trace does not record the direction change, so the oracle cannot see
  this rule. It is checked on the virtual board (the output history of an
  active-low LED shows no on level before the first commanded one) and, for
  a port, by the physical record BVM14 requires.

### Stopping an ejected image

Added for [BVM27](BVM27-live-control.md) section 3. An embedded VM image
runs the same slice engine as the live image and takes a stop source as a
parameter; a native image has stop points only when built with the ejector
option `stop_points` (one hook call and one branch per lap). The native
numbers in this document are for images **without** stop points.

## Reproduction

Everything needed is under `code/fixtures/board-vm/esp32-bench/` (named for
the first board; it covers all three): workloads, oracle, ejector invocation,
the shared bench core, the three board ports, the host tool, the run,
analysis and comparison scripts, and its README's procedure for backing up,
flashing and running each board. Each run directory holds everything the
board sent, the toolchain versions and image hashes, and its summary.
