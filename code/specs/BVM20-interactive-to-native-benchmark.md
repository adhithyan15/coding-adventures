# BVM20 — Interactive-to-native ESP32 benchmark

**Status:** proposed experiment protocol. ESP32 DevKit V1 is the reference
board (see [BVM14](BVM14-board-port-contract-and-qualification.md)).
**Depends on:** the locals and `u32` operations in
[BVM02](BVM02-board-vm-bytecode-ir.md#locals-and-unsigned-integer-operations).

## Question

Board VM's claim is a workflow: develop a hardware program interactively
against a live VM on the board, then *eject* the same program into firmware you
can ship. This experiment asks three things about that workflow on one class of
board:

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
| Live VM | Protocol endpoint + runtime; the host uploads the module and sends RUN | `bench live` over USB-UART |
| Embedded VM | Runtime + the exact module bytes compiled into the image; no protocol | `bench eject --embedded` |
| Native ejection | C function generated from the module, no VM | `bench eject --native` (`board-vm-eject` `native_c`) |
| Hand-written C | A C function a developer would write for the same behaviour | checked-in reference, not generated |

The hand-written build is a yardstick for ejection quality, not a deployment
mode a user would choose.

Every mode calls the same C hook functions for GPIO and time
(`bvm_hook_gpio_open`, `_write`, `_read`, `_close`, `bvm_hook_sleep_ms`). The
hooks record each effect with the Xtensa cycle counter. Instrumentation cost
is therefore the same per effect in every mode, and the trace format is shared.

## Workloads

All workloads use GPIO2 (the DevKit's blue LED) as output. `mix` also reads
GPIO4, configured `INPUT_PULLUP` with nothing attached, so every read is HIGH.
That keeps the expected trace deterministic.

| Name | Shape | What it isolates |
| --- | --- | --- |
| `mix` | 256 iterations: read GPIO4, update a 32-bit state with multiply/add/xor-shift, write the state's top bit to GPIO2. Returns the final state. | Interpretation cost of arithmetic and control flow |
| `toggle` | 500 alternating writes to GPIO2 in a counted loop, no delays (1,000 in the ESP32 pilot; halved so the largest trace fits beside the live endpoint in the Uno R4 WiFi's 32 KB of RAM) | Per-effect dispatch cost |
| `pulse` | Five HIGH/LOW pulses with fixed delays summing to 1,500 ms | Whether interpretation matters when the program mostly waits |

## Oracles

* An independent Python model (`oracle.py`) computes each workload's expected
  effect sequence and return value without using any Board VM code.
* The host runs each module on the Rust runtime with a recording fake HAL;
  its trace must equal the oracle before anything is flashed.
* Every device trial must reproduce the oracle trace exactly (kind, pin,
  level, delay argument) and the return value. A trial that does not match is
  recorded as a failure, never dropped.

## Measurements

* **Effect region:** cycles from entry of the first hook call to exit of the
  last hook call in a run, converted at the measured CPU clock (240 MHz). It is
  identical in definition across modes.
* **Call region:** cycles around the whole run call on the device. For live
  runs this starts when the RUN frame is handed to the device and ends when
  the report is encoded, so it includes per-run validation and protocol work.
* **Transition gap:** for `pulse`, cycles from a sleep hook's return to the
  next write hook's entry.
* **Footprint:** application image bytes, static DRAM/IRAM from the linked ELF
  section sizes, the ejected function's symbol size, and free heap at start.
* **Iteration latency:** host wall-clock time from "parameter edited" to
  "result reported by the board" for ten distinct edits per mode. Live: build
  module, upload, run. Embedded/native: build module, eject, compile, flash,
  reboot, run. Compiles are incremental after a warm-up build.

Each timing cell is 30 trials in one boot session unless stated. We report
median, interquartile range, minimum and maximum. All trials, including
failures, go into the raw CSV.

## Evidence classes

Results are labelled with exactly one of:

* **simulated** — host runs with fake HALs (oracle agreement, ejector tests);
* **device-instrumented** — the ESP32 measuring itself with its cycle counter;
* **physically observed** — an operator or an external instrument.

This experiment's first run uses one unit and device-instrumented timing only.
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

## Reproduction

Everything needed is under `code/fixtures/board-vm/esp32-bench/`: workloads,
oracle, ejector invocation, firmware sketch, host tool, analysis script, and
the raw results of each recorded run with the toolchain versions and image
hashes that produced them.
