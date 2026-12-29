# BVM21 — Board VM against on-board language interpreters

**Status:** draft protocol, not yet run. Harness design added 2026-12-28. Extends
[BVM20](BVM20-interactive-to-native-benchmark.md) with two more ways to run
the same three workloads on the same boards.

## Question

A developer who wants a live loop on a microcontroller today usually puts a
language interpreter on the board: MicroPython for Python, Espruino for
JavaScript. Board VM instead keeps the language on the host. The developer
writes Python or TypeScript there, the SDK compiles it to BVM1 bytecode, and
only the small VM runs on the board, which can later be ejected to C.

For the same program, written in the same language, this experiment asks:

1. **Fidelity.** Do both produce the oracle's exact effect sequence and
   result? (Same oracle as BVM20.)
2. **Speed.** How does each compare per effect and per loop iteration,
   against each other and against ejected C?
3. **Footprint.** Flash and RAM of each firmware image, and RAM free for the
   program.
4. **Iteration.** Edit-to-first-correct-trace latency in each.
5. **Path to shipping.** What each offers when the program is finished:
   MicroPython's frozen modules and `native`/`viper` emitters, Espruino's
   saved code, Board VM's embedded and ejected builds.

## Contenders

| Language | On-board interpreter | Board VM path |
| --- | --- | --- |
| Python | MicroPython: bytecode, `@micropython.native`, `@micropython.viper` | Python SDK (`board-vm-native`) → BVM1 → live, embedded, ejected C |
| JavaScript / TypeScript | Espruino | TypeScript client (`board-vm-client`) → BVM1 → live, embedded, ejected C |

Hand-written C from BVM20 remains the yardstick.

Boards:

| Board | MicroPython | Espruino |
| --- | --- | --- |
| ESP32 DevKit V1 | official port (`ESP32_GENERIC`, ESP-IDF v5.5.2) | official build (`ESP32_IDF4`, ESP-IDF v4.4.8) |
| Raspberry Pi Pico | official port (`RPI_PICO`) | none (Espruino's `PICO_R1_3` is an STM32 board) |
| Arduino Uno R4 WiFi | no official board; a board definition of ours (below) | none |

The Uno R4 WiFi is included at the owner's request (2026-12-28) although
MicroPython has no board for it. Its `renesas-ra` port supports the same
RA4M1 chip (boards `EK_RA4M1`, `RA4M1_CLICKER`), so we add a board
definition, `UNO_R4_WIFI`, linked above the Arduino bootloader (flash from
`0x4000`) and talking over the UART the board's USB bridge serves. Results
on it are labelled "unofficial port".

The board is not checked in as a copy: `interp/micropython/uno_r4_board.py`
derives it from `EK_RA4M1` at build time by exact text replacements, each of
which must match once, and its header lists every difference. Beyond the
clock, console, image address and pins, two were found on the hardware:
FSP 4.4.0 waits at boot for a main-oscillator crystal whenever the PLL's
source is that oscillator, even with the PLL unused, so the PLL source is
disabled; and the Arduino bootloader hands over with interrupts masked, so
the board unmasks them at early init. To fit in the flash the bootloader
leaves, nine built-in modules the workloads do not import, the frozen SD
card driver and the unused ROM-filesystem region are dropped, and the GC
heap is 12,800 bytes (the bench's 528-event trace buffer takes 6.3 KB of
the 32 KB RAM). The interpreter's own configuration (feature level,
computed goto, the Thumb emitter) is as on the official ports.

## Instrumentation must be identical

BVM20's numbers include the cost of recording every effect: each GPIO write
goes through a hook that stores its kind, arguments and cycle counts. An
interpreter measured without that cost would look faster than it is
relative to Board VM, so the comparison must use the same hooks.

* **Required (fair) tier.** Build the interpreter from source with the
  BVM20 hook C file linked in as a native module (a MicroPython user C
  module; an Espruino library). The workload calls the hooks
  (`trace.gpio_write(2, v)`) instead of `machine.Pin`, so every contender
  records each effect through the same C code with the same cycle counter,
  and the same host tool collects and checks the trace.
* **Quick tier (labelled as such).** Official prebuilt firmware, with the
  whole loop timed by the board's cycle counter where the language exposes
  it (`time.ticks_cpu()` on the ESP32) and Board VM timed the same way
  (whole region, no per-effect hooks). Reported separately; never mixed with
  the fair tier.

## Fair-tier harness

The interpreter is a third host for the BVM20 bench core, beside the VM and
native C:

* `core/bench_core.c` gains a build mode `BVM_MODE_INTERP`. Its trial loop
  is the native loop: `bench_workload()` runs the workload once between two
  cycle-counter reads. In this mode `bench_workload()` calls the function
  the language registered, and maps its result (an integer, or an
  exception) to the trial status the host already checks.
* For MicroPython, a user C module `bvmbench` compiles `bench_core.c`
  unchanged with a port file `bench_port_micropython.c`. The port reads the
  same cycle counter as BVM20 (CCOUNT on the ESP32, the extended SysTick on
  the Pico, DWT on the RA4M1), drives the pins with the primitive BVM20's
  firmware reaches (ESP-IDF `gpio_set_level`, which Arduino's
  `digitalWrite` wraps; the RP2040's SIO through pico-sdk `gpio_put`; on
  the RA4M1, one PCNTR3 store, which is what FSP's `R_IOPORT_PinWrite`
  under Arduino's `digitalWrite` does, rather than MicroPython's PFS path
  with a write-protect unlock per write), and uses the interpreter's own
  console stream as the serial link. The module exposes the six hooks
  (`gpio_open`, `gpio_write`, `gpio_read`, `gpio_close`, `sleep_ms`,
  `now_ms`) and `serve(fn, name, variant)`. On renesas-ra the console is
  read from the port's receive ring buffer, because that port's
  `mp_hal_stdio_poll()` does not report bytes waiting on the REPL UART.
  `serve` answers the BVM20 host commands (`#I`, `#T n`, `#R`) and one more,
  `#X`, which returns to the REPL so the host can upload an edited workload.
* For Espruino, the same C files form a library (`libs/bvmbench`) with
  Espruino's wrapper comments for the same functions; see
  [Espruino on the ESP32](#espruino-on-the-esp32) below.
* The chunks report the build as `mode=mpy_bytecode`, `mpy_native`,
  `mpy_viper`, `espruino_source`, `espruino_ram` or `espruino_flash`, with
  the board name BVM20 uses, so the host
  tool, the run-status gate and the analysis treat these as further builds
  of the same run. The host reaches the console at the interpreter's baud
  (board names with `-mpy`, for example `esp32-mpy`) and uploads workloads
  through MicroPython's raw REPL (`bvm-bench mpy-put`).
* Every contender runs at the CPU clock the board's BVM20 firmware uses.
  MicroPython's ESP32 build defaults to 160 MHz against Arduino's 240 MHz,
  so the generated `main.py` sets `machine.freq()` before serving when it
  differs, and the boot chunk reports the clock in force. `sweep.py` fails
  a cell whose boot chunk reports another clock.
* `sweep.py` runs a board's nine cells and records the run in `meta.json`
  (commit, uncommitted files, firmware and host SHA-256, status), as
  `bench.py` does for BVM20. `compare_interp.py` puts it beside the
  board's BVM20 run with `analyze.analyse_cell`, the single definition of
  every measure, and fails closed unless both runs are complete and clean,
  every trial matched the oracle, and every boot chunk names the same
  board and clock.

### Espruino on the ESP32

Espruino `RELEASE_2V29` has no port for the Raspberry Pi Pico or the RA4M1,
so it runs on the ESP32 DevKit V1 only. The board file is `ESP32_IDF4`, the
one that builds with ESP-IDF 4.4.8 (the older `ESP32` board needs IDF 3).

* `interp/espruino/build_espruino.sh` builds from a fresh clone of the
  pinned source. Changes to Espruino's own configuration: the CPU default is
  240 MHz instead of 160 MHz (three `sdkconfig` lines, replaced exactly),
  and the four bench files are compiled `-O2`. The interpreter keeps the
  build's own settings. So this image is not the official one: it is faster
  clocked and carries the library.
* The port reads CCOUNT, drives pins with `gpio_set_level` (as the
  MicroPython port does), and reads and writes through Espruino's console.
  Its delay sleeps whole FreeRTOS ticks (the tick is 100 Hz) and spins the
  rest, so `sleep_ms` is not rounded to 10 ms.
* Bluetooth and Wi-Fi are on by default in Espruino. No other contender has
  a radio running, so the sweep switches both off (a setting stored on the
  board), every boot chunk reports them, and a cell with either on fails.
* Espruino has one interpreter. Its `"jit"` functions and `E.compiledC` /
  `"compiled"` functions produce ARM Thumb code, which the ESP32's Xtensa
  cores cannot run. What does vary is where the source is and what form it
  takes, so there are three variants: `source` (text in RAM, like code typed
  at the REPL), `ram` (the same function marked `"ram"`: in RAM with reserved
  words as one-byte tokens) and `flash` (read in place from flash, like
  saved code). Each cell's boot chunk reports where the code is (`code=`)
  and whether it is tokenised (`tokens=`), and a mismatch fails the cell.
* JavaScript numbers are doubles. `mix` keeps its state in 32 bits with
  `| 0` and `>>> 0`. Espruino has no `Math.imul`; `state * 1664525 +
  1013904223` stays below 2^53, so it is exact before being cut to 32 bits.
* Workloads are uploaded through the REPL (`bvm-bench espruino-put`), which
  has no machine protocol. Espruino fills its input buffer without a lock,
  so input can be lost; the host checks the board's CRC-32 of each file and
  retries, and says when it had to.
* The same library builds into Espruino for Linux, where
  `test_espruino_linux.py` runs all nine cells through the host tool's own
  upload and collect code and checks them against the oracle. That checks
  the harness, not the ESP32 port, and is never a measurement.

Iteration latency in the interpreters is measured as in BVM20's live mode,
from saving the edit to the first correct trace: `#X`, upload the edited
module through the interpreter's own file transfer (raw REPL), soft reset,
`#T 1`.

## Workloads

`mix`, `toggle` and `pulse` exactly as BVM20, written idiomatically in each
language, with the arithmetic forced to 32 bits where the language's
integers are wider (`& 0xFFFFFFFF` in Python, `>>> 0` / `Math.imul` in
JavaScript). The written-out sources are checked in beside the BVM20
workloads, and each must match the oracle before it is timed. MicroPython
runs three variants: plain bytecode, `native` and `viper`.

## Measures

As BVM20: effect region, call region, effect gap, footprint, iteration
latency, 30 trials per cell, median/IQR/range, the same run-status gate and
provenance (commit, clean tree, interpreter version and build hash).

## Dependencies

Approved by the owner on 2026-12-28 ("download both the quick and fair
versions"), and pinned:

* MicroPython v1.29.0 source, with the submodules its ESP32, RP2040 and
  Renesas RA ports need.
* ESP-IDF v5.5.2 (MicroPython's ESP32 port) and v4.4.8 (Espruino's
  `ESP32_IDF4` board), with the tools their installers fetch (compilers,
  CMake, Ninja).
* Arm GNU Toolchain 14.3.rel1 (arm-none-eabi GCC 14.3.1), checked against
  Arm's published SHA-256.
* Espruino `RELEASE_2V29` source.
* For the quick tier, the official images `ESP32_GENERIC-20260824-v1.29.0.bin`,
  `RPI_PICO-20260824-v1.29.0.uf2` and `espruino_2v29_esp32.bin`, with their
  SHA-256 recorded in the run's provenance.

## Status (2026-12-28)

Done: the MicroPython fair tier on all three boards (effect region, call
region and effect gap). The Espruino fair tier is built and tested on the
host, and not yet run on a board. Not yet: the quick tier, iteration
latency and footprint for the interpreters, and the Python and TypeScript
SDK paths producing the BVM1 modules (the BVM20 modules are the ones run).

## Risks

* The fair tier changes the interpreters' builds (one added module). That is
  stated, and the module only records; it does not change the interpreter.
* Idiomatic code differs between languages; we publish every workload
  source so readers can judge whether one side was written unfairly.
* MicroPython's `viper` gives up Python semantics for speed; it is reported
  as a variant, not as "MicroPython".
* Espruino allocates from a fixed pool of small variables and collects
  garbage when it runs out, so a trial may include a collection; the pool
  size and free count are in the boot chunk.
* Espruino reads the source of a function each time it runs it: the speed of
  a JavaScript workload depends on the length of its names and its comments.
  The workloads keep comments outside the function bodies.
* The Uno R4 WiFi MicroPython build is ours, not the project's; a slow
  result there may be our board definition's fault (clock or flash wait
  states set wrongly), so its boot chunk reports the CPU clock it measured
  and the analysis refuses a clock that does not match the board's. Its
  smaller GC heap makes collections more frequent where a workload
  allocates (`mix` in bytecode and `native` allocates big integers on
  32-bit ports), which counts against MicroPython there.
