# BVM21 — Board VM against on-board language interpreters

**Status:** fair tier run on all three boards (2026-12-28; see Status).
Harness design added 2026-12-28; WebAssembly contenders added 2026-12-28. Extends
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
| C, compiled to WebAssembly | wasm3 (interpreter); WAMR (classic and fast interpreters) | Board VM live, embedded, ejected C |

Hand-written C from BVM20 remains the yardstick. WebAssembly is not a
language on the board but a portable bytecode: the program is compiled on
the host, as with Board VM, and the board runs a general-purpose bytecode
interpreter instead of Board VM's. It is the nearest existing alternative
to Board VM's own design, so it is measured beside it (owner's request,
2026-12-28). See [WebAssembly](#webassembly) below.

Boards:

| Board | MicroPython | Espruino |
| --- | --- | --- |
| ESP32 DevKit V1 | official port (`ESP32_GENERIC`, ESP-IDF v5.5.2) | official build (`ESP32_IDF4`, ESP-IDF v4.4.8) |
| Raspberry Pi Pico | official port (`RPI_PICO`) | none (Espruino's `PICO_R1_3` is an STM32 board) |
| Arduino Uno R4 WiFi | no official board; a board definition of ours (below) | none |

| Board | wasm3 v0.9.0 | WAMR 2.4.6 |
| --- | --- | --- |
| ESP32 DevKit V1 | yes | classic and fast interpreters (ESP-IDF platform) |
| Raspberry Pi Pico | yes | none: no platform layer for a bare-metal port |
| Arduino Uno R4 WiFi | yes | none: no platform layer for a bare-metal port |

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
  clocked and carries the library. One line of Espruino's ESP32 start-up is
  replaced, exactly and fail-closed: it sizes the variable store from the
  total free heap, and once both radios are off that exceeds the largest
  free block, so the stock image (the official `espruino_2v29_esp32.bin`
  too) crash-loops at boot. The store is capped at the largest free block
  less 8 KiB (7,314 variables in the runs). Source paths are mapped to fixed
  prefixes, as in BVM20's builds, and the image is refused if one remains.
* The port reads CCOUNT, drives pins with `gpio_set_level` (as the
  MicroPython port does), and reads and writes through Espruino's console.
  Its delay sleeps whole FreeRTOS ticks (the tick is 100 Hz) and spins the
  rest, so `sleep_ms` is not rounded to 10 ms; a delay of a tick or more
  yields at least one tick, so the idle task runs between trials (without
  that, the task watchdog's report landed inside a trace). ESP-IDF's
  `gpio` log is set to errors only: its INFO line at each `gpio_config`
  otherwise landed inside the trace chunks.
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

### WebAssembly

Each workload is written once in C (`interp/wasm/workloads/`) and compiled
with the WASI SDK 35 (clang 23.1.6) to a freestanding wasm32 module: MVP
features, no WASI, no C library, no stack and no linear memory (every value
is a local). Its only imports are five effects in module `bvm`
(`gpio_open`, `gpio_write`, `gpio_read`, `gpio_close`, `sleep_ms`), and
`wasm_module.py` refuses any module with more. The modules are 174, 265
and 346 bytes.

A runtime is built into the board's own BVM20 firmware, not into an
interpreter's: `build.sh` has a `hosted` mode that compiles the BVM20 core
and port with a `bench_workload()` that runs the module under the runtime.
So every effect is recorded by the very code that records Board VM's, on
the same port (Arduino core on the ESP32 and Uno R4, the Rust port on the
Pico). Each runtime import checks its arguments against the hook's C types
and turns a refused hook into a trap (a faulted trial). The module is
loaded on the first trial, before its first effect, so loading is outside
every reported measure, as Board VM's upload is. One image per workload.

* wasm3 v0.9.0 with its own embedded configuration (1 KiB code pages, no
  cascaded opcodes; operations in IRAM on the ESP32), sources at `-O3` as
  its ESP32 example builds them, a 1 KiB wasm stack. On the Pico, which has
  no `malloc` in the bench port, wasm3's 48 KiB fixed heap.
* WAMR 2.4.6, classic and fast interpreters, ESP32 only: WAMR's own source
  list and definitions for an ESP-IDF Xtensa build, at `-O3`. WAMR's
  ESP-IDF platform calls `pthread_self()`, which ESP-IDF answers only on a
  thread `pthread_create` made, so WAMR runs on one thread of its own,
  pinned to the bench's core (the cycle counter is per core) at the same
  priority; each trial is handed to it. The hand-off is inside the call
  region, outside the effect region and every gap.
* Not run: WAMR's AOT mode (`wamrc`), the WebAssembly analogue of ejection
  to C. WAMR 2.4.6 ships `wamrc` for macOS only as an x86_64 build whose
  LLVM has no Xtensa backend; WAMR's Xtensa route builds Espressif's LLVM
  fork from source, beyond this experiment's download limit. Not run:
  WAMR on the Pico and the Uno R4, which would need a new WAMR platform
  port.

On the Uno R4 the sweep reads the board's facts again after each cell's
trials, without a reset, and fails a cell whose stack ran out (wasm3 uses
the 2 KiB bench stack and 4.2 KB of the heap there).

Iteration latency in the interpreters is measured as in BVM20's live mode,
from saving the edit to the first correct trace: `#X`, upload the edited
module through the interpreter's own file transfer (raw REPL), soft reset,
`#T 1`.

### Four more engines (design)

[BVM21a](BVM21a-four-more-engines.md) designs the same comparison for Lua
5.4, Berry, JerryScript and AtomVM: which boards each supports, how each
is embedded, how each gets exact 32-bit results, and the check that
refuses a row whose run differs from Board VM's. Nothing in it is built
or measured yet.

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

Added 2026-12-28 (GitHub issue #24200), because the first runs could not be
compared fairly:

* **CPU cycles per loop iteration** (effect region / iterations) for every
  engine and workload. It is the primary figure for `mix`, whose two gap
  groups make its median gap no operation's cost.
* **Flash clock and read mode** read back from every image and put on its
  boot line. The first MicroPython and Espruino images ran flash at 40 MHz
  DIO beside Board VM's 80 MHz QIO. All images are now built at Board VM's
  settings (ESP32 80 MHz QIO; Pico quad W25Q080 at
  `clk_sys`/2; before 2026-12-29 Board VM's Pico image, the tagged
  `board-vm-v1.0` one included, read flash with `03h` at 62.5 MHz, above
  that command's 50 MHz limit), and a
  comparison refuses differing, missing or (unless allowed) unknown values.
* **Build flags and SDK release** recorded per image. Espruino is measured
  twice: as it ships (`-Og`, engine `espruino`) and at `-O2` (engine
  `espruino_o2`).
* **Fault behaviour** of Board VM: programs that exhaust the stack, the
  program store or reopen a busy pin must get a typed error and leave the
  board controllable (`bvm-bench faults`). Its bytecode cannot express
  recursion, and **the stack cases are refused at upload** by the validator:
  no run-time stack overflow happens on a board.
* **Net of in-hook time** beside gross cycles per iteration; engines are
  compared on net. The Uno R4's flash fields are `n/a`.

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
* WASI SDK 35 (`wasi-sdk-35.0-arm64-macos.tar.gz`, SHA-256 checked against
  the release's published digest), wasm3 `v0.9.0` and WAMR `WAMR-2.4.6`
  source from their GitHub tags (approved 2026-12-28, "Download what you
  need").
* For the quick tier, the official images `ESP32_GENERIC-20260824-v1.29.0.bin`,
  `RPI_PICO-20260824-v1.29.0.uf2` and `espruino_2v29_esp32.bin`, with their
  SHA-256 recorded in the run's provenance.

## The headline rows

The row quoted for an engine is the engine as its project builds release
images ([BVM21a, "The headline rule"](BVM21a-four-more-engines.md#the-headline-rule)).
A different optimisation level is a different, labelled row, and is never
quoted as "the engine". Core is the ESP32 core the bench runs on, which every
image now reports on its boot line (the Pico and the Uno R4 run core 0). The
values below are from source and are read back by the next runs.

| Engine | Headline row: as the project ships | Variant rows | Core (ESP32) | Departures from the project's build, stated on the row |
| --- | --- | --- | --- | --- |
| Board VM | its release build | none | core 1 | none |
| MicroPython | the port's own board configuration and flags (`ESP32_GENERIC`, `RPI_PICO`), bytecode | `native`, `viper` (forms, not flag variants) | core 1 | the Uno R4 board definition is ours |
| Espruino | the `ESP32_IDF4` release build, interpreter compiled `-Og` | Espruino `-O2` | **core 0** (its source pins it; recorded, not gated) | radios switched off; variable store capped |
| wasm3 | its embedded configuration at `-O3` | none | core 1 | none |
| WAMR classic, fast | its ESP-IDF interpreter build at `-O3` | none | core 1 | runs on a thread of its own |

Four things change for rows already published:

1. Espruino's `-O2` image is a labelled variant; its headline stays `-Og`.
2. Every run made before the shared scaffolding of BVM21a (N0) is run
   again, Board VM's included: `compare_interp.py` refuses a run whose boot
   lines name no core, or that has no placement record or (for an
   interpreter) no flashed controls. The MicroPython and Espruino ESP32 rows
   also need it because they were measured with flash at 40 MHz.
3. Espruino's row carries "core 0".
4. Trial 1 is left out of wasm3's and WAMR's call regions (the engine is
   loaded inside it).

## Status (2026-12-28)

Done: the fair tier for MicroPython on all three boards, Espruino on the
ESP32, wasm3 on all three boards and WAMR's two interpreters on the ESP32
(effect region, call region and effect gap; 30 trials per cell, every
trial matching the oracle, clean trees). Not yet: the quick tier,
iteration latency and footprint for the interpreters, and the Python and
TypeScript SDK paths producing the BVM1 modules (the BVM20 modules are the
ones run).

The table below predates the flash-clock and per-iteration rules above: its
MicroPython and Espruino figures were measured with flash at 40 MHz, and it
is to be replaced by the reruns.

Effect gap, CPU cycles between one effect's end and the next one's start,
median of 30 trials (`toggle` / `mix`):

| Contender | ESP32 (240 MHz) | Pico (125 MHz) | Uno R4 (48 MHz) |
| --- | --- | --- | --- |
| Board VM live | 1,380 / 1,471 | 1,349 / 1,455 | 1,254 / 1,338 |
| Board VM ejected C (`native`) | 61 / 62 | 106 / 101 | 76 / 78 |
| MicroPython bytecode | 1,262 / 3,285 | 1,393 / 1,858 | 1,258 / 971 |
| MicroPython `viper` | 420 / 456 | 559 / 586 | 514 / 492 |
| Espruino (fastest variant, `ram`) | 347,568 / 357,458 | — | — |
| wasm3 | 584 / 454 | 587 / 468 | 392 / 382 |
| WAMR classic | 1,100 / 1,602 | — | — |
| WAMR fast | 941 / 925 | — | — |

On every board wasm3's general-purpose interpreter spends less than half
of Board VM's live cycles between effects, and is close to MicroPython's
`viper` (which gives up Python semantics). `mix`'s gap is smaller than
`toggle`'s for wasm3 because `mix` alternates reads and writes, so each
gap holds half an iteration. Run directories, environments and per-cell
ranges are in the evidence (`bvm21-runs/<board>-<contender>-<run>`).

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
