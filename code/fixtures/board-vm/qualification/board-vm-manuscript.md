---
title: "Develop Live, Ship Native"
subtitle: "One bytecode VM from interactive hardware development to standalone firmware on three microcontrollers"
date: "Working manuscript · December 2026"
geometry: "margin=0.83in"
fontsize: 11pt
colorlinks: true
linkcolor: teal
urlcolor: teal
secnumdepth: 2
---

## Abstract {.unnumbered}

Board VM is a small bytecode virtual machine for microcontrollers. A
developer runs a program on the board interactively, changing it and seeing
the effect in milliseconds, and when it is right *ejects* it: the same
bytecode becomes either firmware that boots with the VM and the program built
in, or C code with no VM at all. We measure that workflow on three boards
with different instruction sets, clocks and memory sizes: an ESP32 DevKit V1
(Xtensa, 240 MHz), an Arduino Uno R4 WiFi (Cortex-M4, 48 MHz, 32 KB RAM) and a
Raspberry Pi Pico (Cortex-M0+, 125 MHz). Three workloads run 30 times in each
of four builds: the live VM, the embedded VM, ejected C, and hand-written C as
a yardstick. Every trace is checked against an oracle effect by effect. In
the final run, all 1,080 trials on the three boards produced the oracle's
exact effect sequence and result. Ejected C ran within 1% of the
hand-written C and was within 16 bytes of its size. The VM costs 21–32×
on tight loops of arithmetic and pin I/O and nothing measurable when the
program mostly waits. An edit reaches the board in 4–85 ms live, against
4.4–33 seconds to rebuild and reflash. Everything needed to repeat the
experiment, including the raw board output of every run, is published with
it; we also report what it took to make the measurements trustworthy,
including two stack overflows that every functional test had passed.

# Introduction

Writing firmware is slow to iterate. Each change means a compile, a flash
and a reset, often tens of seconds, before the developer sees whether an LED,
a motor or a sensor did what they meant. Interpreters on the board, such as
MicroPython, remove that wait but stay in the shipped product, with their
memory and speed costs. Board VM tries to keep both: develop against a live
interpreter, then remove it when the program is done.

There is one VM. The interpreter (`board-vm-runtime`) is the same Rust code
wherever it runs. A program is a BVM1 module: compact bytecode whose effects
on the hardware are calls to numbered capabilities (open a pin, write it,
sleep). The program can be deployed three ways:

* **Live**: the firmware holds the interpreter and a protocol endpoint, and
  the host uploads the module over USB serial and runs it. This is the
  development loop.
* **Embedded**: the firmware holds the interpreter and the module's exact
  bytes, and runs it at boot. No host, no protocol.
* **Ejected**: the module is translated to C and compiled. The firmware holds
  no VM.

Ejection does not produce faster bytecode; it produces native code. The
question this paper answers is whether that path keeps its promises: that the
ejected program does exactly what the live one did, how close it is to code a
person would write, and what the developer pays for the live loop.

We ask three questions, on each of three boards:

1. **Fidelity.** Do all four builds perform the same ordered pin effects and
   return the same result?
2. **Cost.** What does each build cost in execution time, flash and RAM, and
   where does the time go?
3. **Interactivity.** How long is one edit-and-observe iteration in each
   mode?

Each part of this workflow has precedents: interpreters with a live loop on
the board, firmware that freezes bytecode beside its interpreter, and
ahead-of-time compilation of bytecode for small devices (Section 8). What we
have not found before is the combination: one bytecode that is the live
program and also the input to an ejection that leaves no VM in the image,
with the ejected program checked against the live one, effect by effect, on
real boards. Our contributions are that combination's measurement on three
instruction sets, the harness that makes it repeatable on any board with a
small port, and an account of the failures we found on the way, which are
the kind a functional test does not catch.

# System

## One bytecode, admitted per board

A BVM1 module holds a code section and a constant pool. Its instructions are
stack operations, local variables, 32-bit arithmetic, conditional and
unconditional jumps, and `CALL` with a capability number. The capability
numbers used here are GPIO open, write, read and close (0x01–0x04), sleep in
milliseconds (0x10) and a millisecond clock (0x11).

A board advertises the capabilities it provides. Before a module runs, it is
*admitted*: validated against those capabilities and the VM's stack limit.
Every jump must land on an instruction boundary inside the code, every
`CALL` must name an advertised capability, and the stack depth must stay
within bounds on every path. A module that asks for a capability the board
lacks is refused before it starts, not when it reaches the call. On the
device, a program is admitted once when it is stored or started; a
background run re-admits it only if the board's capabilities change.

## Ejection

`board-vm-eject` produces two kinds of output from a module.

*Embedded* output is the module's bytes in a C array, linked with the
interpreter.

*Native* output is a C function. The ejector interprets the module
abstractly: it tracks the stack and locals at each instruction, which handle
belongs to which open pin, and which pins are open, and emits one C
statement per instruction with the stack slots as C locals. Jumps become
`goto`s. It accepts only programs whose shape it can prove: matching stack
depths where control flow joins, no pin opened twice, every pin closed on
every exit. Anything else is refused at ejection time, with the reason,
rather than compiled into code that might behave differently. The C calls
the same hook functions for effects as the VM does.

## Board ports

The board-specific part of every build is a port of about a dozen functions
(Section 3.2). Everything above it (VM, ejected code, measurement hooks,
trace format, run loop) is shared C and Rust compiled for each board.
Adding a board means writing that port.

# Experimental design

The full protocol is specification BVM20 in the repository (`code/specs/BVM20-interactive-to-native-benchmark.md`). This section
summarizes it.

## Builds

| Build | What runs on the board | Produced by |
| --- | --- | --- |
| Live VM | Interpreter and protocol endpoint; the host uploads the module and sends RUN | the board's normal firmware |
| Embedded VM | Interpreter and the module's exact bytes, run on command | `board-vm-eject`, embedded output |
| Ejected C | The C function generated from the module; no VM | `board-vm-eject`, native output |
| Hand-written C | A C function written by us for the same behaviour | checked in, not generated |

The hand-written build is a yardstick for ejection quality, not a mode a
user would choose. All four builds of a workload run the same module bytes
or are derived from them, and every board runs byte-identical modules.

## Boards

| Board | CPU | Clock | RAM | Cycle counter | Pins (out, in) |
| --- | --- | --- | --- | --- | --- |
| ESP32 DevKit V1 | Xtensa LX6 | 240 MHz | 320 KB | CCOUNT | GPIO2, GPIO4 |
| Arduino Uno R4 WiFi | Renesas RA4M1, Cortex-M4F | 48 MHz | 32 KB | DWT CYCCNT | D2, D4 |
| Raspberry Pi Pico | RP2040, Cortex-M0+ | 125 MHz | 264 KB | SysTick, extended to 32 bits | GPIO2, GPIO4 |

Each port provides a cycle counter, pin open/write/read, a delay and a
millisecond clock, non-blocking serial, reset, bootloader entry, a panic stop
and a line of board facts (chip, clock, memory, stack). A port must refuse a
pin mode its hardware cannot provide rather than substitute another; the
refusal is recorded and the open fails, as it would on the VM. The Uno R4
WiFi's main stack is 1 KB with no overflow trap, so the benchmark runs on its
own 2 KB stack there (Section 5.1). One unit of each board was used.

## Workloads

All workloads drive pin 2. `mix` also reads pin 4, configured as an input
with its pull-up enabled and nothing attached, so every read is high and the
expected trace is fixed.

| Name | Shape | What it isolates |
| --- | --- | --- |
| `mix` | 256 iterations: read pin 4, update a 32-bit state with multiply, add and xor-shift, write the state's top bit to pin 2. Returns the state. | Interpretation cost of arithmetic and control flow |
| `toggle` | 500 alternating writes to pin 2 in a counted loop, no delays | Per-effect dispatch cost |
| `pulse` | Five high/low pulses with fixed delays totalling 1,500 ms | Whether interpretation matters when the program mostly waits |

`toggle` uses 500 writes so that its trace (one record per effect) fits in
the Uno R4 WiFi's RAM beside the live VM.

## Measurement

Every build reaches the hardware through the same hook functions, which
record each effect's kind, arguments and start and end cycle counts in a
trace buffer. Instrumentation therefore costs the same per effect in every
build. On the Pico, SysTick (24 bits) is extended to 32 bits by counting its
wraps.

We report:

* **Effect region**: cycles from the start of the first effect to the end of
  the last, converted at the clock the board reports at boot. The headline
  time.
* **Call region**: the whole run as the firmware sees it. For the live VM it
  includes receiving and decoding the RUN request and sending the report.
* **Effect gap**: cycles from one effect's end to the next one's start, the
  median within a trial. It is the work done between effects, in cycles, so
  it compares across boards with different clocks.
* **Footprint**: program storage and static RAM of each linked image.
* **Stack**: on the Uno R4 WiFi, the deepest stack use, measured by painting
  the stack at boot.
* **Iteration latency**: host wall-clock time from saving an edit to the
  first correct trace from the board, for ten distinct edits per mode. Live:
  compile and upload the module, then run. Embedded and ejected: eject,
  build, flash, reboot, run.

Each cell is 30 trials. We report the median, interquartile range and range
over trials that arrived intact and matched the oracle.

## Fidelity oracle and link integrity

A reference model computes each workload's exact effect sequence and result.
A trial matches only if every effect (kind, pin, value) and the result are
identical. Every text chunk the board sends ends with a 32-bit FNV-1a hash
of its bytes; a chunk that fails the hash is counted as corrupt in transit,
apart from mismatches, and excluded from timing, so a lost digit in a
timestamp cannot pass as a measurement.

## Procedure and provenance

One command (`bench.py <board> <port> <run-dir>`) builds every image from
the checked-out source, flashes each in turn, collects the trials, runs the
iteration edits, and records the source commit, the files that were
uncommitted at the start, every retry, and a final status. A second command
(`record_env.sh`) records toolchain versions and the SHA-256 of every
image and module flashed. The analysis (`analyze.py`) reports a run as
complete only if every cell has every trial, intact and matching; the run
finished; the source tree was clean; no stack reached its limit; and every
iteration edit was correct. Otherwise it lists the problems and exits with
an error. Only complete runs are reported as results here.

The final run (run c) used commit `0bf2f51b9c4`, built all images from it on
a clean tree, and ran the three boards one after another. Two earlier runs
of the ESP32 and Pico (a, b) and a partial earlier Uno R4 run (b) are
reported as repeats in Section 4.6.

**Evidence class.** All timings are *device-instrumented*: the board measures
itself with its own cycle counter. We did not measure the pins externally
with a logic analyzer.

# Results

## Fidelity

| Board | Cells | Trials requested | Intact | Match oracle |
| --- | --- | --- | --- | --- |
| ESP32 DevKit V1 | 12 | 360 | 360 | 360 |
| Raspberry Pi Pico | 12 | 360 | 360 | 360 |
| Arduino Uno R4 WiFi | 12 | 360 | 360 | 360 |

: Fidelity in the final run. A cell is one build running one workload.

Every trial of every build on every board performed the oracle's exact
effect sequence and returned its result: 360 of 360 per board, with
no chunk corrupted in transit and no retry.

## Execution time

| Board | Workload | Live VM / ejected C | Embedded VM / ejected C | Ejected C / hand-written C |
| --- | --- | --- | --- | --- |
| ESP32 | mix | 23.87× | 27.11× | 1.01× |
| ESP32 | toggle | 21.27× | 21.25× | 1.00× |
| ESP32 | pulse | 1.00× | 1.00× | 1.00× |
| Pico | mix | 31.54× | 29.22× | 1.01× |
| Pico | toggle | 27.53× | 25.21× | 1.00× |
| Pico | pulse | 1.00× | 1.00× | 1.00× |
| Uno R4 WiFi | mix | 27.41× | 27.57× | 1.00× |
| Uno R4 WiFi | toggle | 27.01× | 27.17× | 1.00× |
| Uno R4 WiFi | pulse | 1.00× | 1.00× | 1.00× |

: Median effect region, as a ratio. Each cell is the median of 30 trials.

Three things stand out.

*Ejected C is as fast as hand-written C.* Across all boards and workloads the
ratio is 1.00–1.01. On `mix` the ejected function does two cycles more
work between effects than the hand-written one on the ESP32 (62 against
60) and on the Pico (101 against 99), and the same on the Uno R4 WiFi
(80); on `toggle` the two are equal to within one cycle.

*The VM costs 21–31× on tight loops.* Between two effects, the ejected C
does 60–101 cycles of work and the VM 4,584–6,581 (the effect-gap table
below). The
ratio is similar on all three instruction sets, which suggests it is a
property of the interpreter's design (a decode-and-dispatch loop with a
bounds check per instruction) more than of any one CPU. It is typical of
bytecode interpreters on microcontrollers rather than a floor: published
interpreters range from about 5× to over 70× (Section 8).

*The VM costs nothing measurable when the program waits.* `pulse` spends
1,500 ms in delays; every build's effect region is within 0.03% of
1,500 ms. What remains is the transition after each delay: 11–40 µs in the
VM against 0.3–1.5 µs in C, which matters only for timing-critical
signalling.

| Board | Clock | Live VM | Embedded VM | Ejected C | Hand-written C |
| --- | --- | --- | --- | --- | --- |
| ESP32 | 240 MHz | 6,332 (26.4 µs) | 6,581 (27.4 µs) | 62 (0.26 µs) | 60 (0.25 µs) |
| Pico | 125 MHz | 5,448 (43.6 µs) | 5,441 (43.5 µs) | 101 (0.81 µs) | 99 (0.79 µs) |
| Uno R4 WiFi | 48 MHz | 4,584 (95.5 µs) | 4,624 (96.3 µs) | 80 (1.67 µs) | 80 (1.67 µs) |

: Median gap between consecutive effects on `mix`, in CPU cycles (and time).

The live VM and embedded VM are the same interpreter, and they mostly cost
the same. The live call region adds 0.5–3.0 ms for receiving the request
and sending the report, outside the effect region.

## Footprint

| Board | Build | Program storage | Static RAM | Storage over ejected C | RAM over ejected C |
| --- | --- | --- | --- | --- | --- |
| ESP32 | Live VM | 338,745 | 40,972 | +52,956 | +12,232 |
| ESP32 | Embedded VM | 311,825 | 30,356 | +26,036 | +1,616 |
| ESP32 | Ejected C | 285,789 | 28,740 | | |
| ESP32 | Hand-written C | 285,801 | 28,740 | +12 | 0 |
| Pico | Live VM | 51,288 | 24,024 | +32,800 | +12,220 |
| Pico | Embedded VM | 29,420 | 13,412 | +10,932 | +1,608 |
| Pico | Ejected C | 18,488 | 11,804 | | |
| Pico | Hand-written C | 18,500 | 11,804 | +12 | 0 |
| Uno R4 WiFi | Live VM | 97,460 | 22,728 | +43,104 | +7,488 |
| Uno R4 WiFi | Embedded VM | 76,232 | 16,208 | +21,876 | +968 |
| Uno R4 WiFi | Ejected C | 54,356 | 15,240 | | |
| Uno R4 WiFi | Hand-written C | 54,372 | 15,240 | +16 | 0 |

: Footprint in bytes, from each board's toolchain, for the `mix` builds. The
ESP32 figures include the Arduino core and ESP-IDF; the live build holds no
workload.

Ejected C is 12–16 bytes smaller than the hand-written C and uses the same
RAM. The embedded VM adds 11–26 KB of program storage and about 1–1.6 KB
of RAM over ejected C; the live VM, with the protocol endpoint, adds
33–53 KB and 7.5–12 KB. On the Uno R4 WiFi's 32 KB of
RAM, that difference decides whether a live VM fits at all (Section 5.1).

## Iteration latency

| Board | Live VM | Embedded VM | Ejected C |
| --- | --- | --- | --- |
| ESP32 | 0.017 s | 33.2 s | 32.1 s |
| Pico | 0.004 s | 4.6 s | 4.4 s |
| Uno R4 WiFi | 0.085 s | 15.1 s | 13.6 s |

: Median iteration latency over ten edits: from saving an edit to the first
correct trace on the host.

An edit reaches the board in 4–85 ms live. Through a rebuild and reflash
it takes 4.4–4.6 s on the Pico, 13.6–15.1 s on the Uno R4 WiFi and
32–33 s on the ESP32; the difference between boards is mostly toolchain and flashing,
not the program. Every one of the 90 edits produced the correct trace.

## Repeatability

| Board | Run | Live `mix` | Embedded `mix` | Ejected `mix` | Live `toggle` | Embedded `toggle` | Ejected `toggle` |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ESP32 | a | 15,101 | 15,094 | 554 | 11,813 | 13,568 | 557 |
| ESP32 | b | 13,222 | 14,111 | 556 | 11,696 | 13,457 | 548 |
| ESP32 | c | 13,229 | 15,026 | 554 | 11,698 | 11,685 | 550 |
| Pico | a | 24,408 | 22,919 | 779 | 20,233 | 19,893 | 778 |
| Pico | b | 23,044 | 22,737 | 779 | 19,955 | 19,632 | 778 |
| Pico | c | 24,566 | 22,757 | 779 | 21,426 | 19,619 | 778 |
| Uno R4 WiFi | b | 53,766 | 54,332 | 1,932 | 46,993 | 47,528 | 1,742 |
| Uno R4 WiFi | c | 53,841 | 54,140 | 1,964 | 47,055 | 47,320 | 1,742 |

: Median effect region in microseconds across runs. Run a used commit
`b26b33e5778`, run b `98b1d123a01` (with uncommitted documentation edits,
so it is a repeat, not a result) and run c `0bf2f51b9c4`. The Uno R4 WiFi's
run b stopped before its hand-written cells (Section 5.2); the cells shown
are complete.

The runs used different commits and were flashed and collected separately.
Ejected C moved by at most 1.7% between runs on every board. The VM moved
by under 0.5% on the Uno R4 WiFi, but by up to 14% on the ESP32 (embedded
`toggle`, 13,457 to 11,685 µs) and 7% on the Pico (live `toggle`), while
the spread within any one run stayed a few cycles. The interpreter's code
changed between these commits (Section 5.1 describes one change), so part
of this is real; but a change between runs b and c that did not touch the
interpreter's loop moved the ESP32's embedded `toggle` by 13%. Section 6
discusses why. We therefore read the VM's cost as a range, 21–32×, not as
one figure per board.

# What it took to make the measurements trustworthy

Several problems surfaced only on hardware, and none of them made a
functional test fail. We report them because a reader repeating this work on
another board will meet the same ones.

## Stack overflows that passed every test

The Uno R4 WiFi's Arduino core gives the main stack 1 KB at the top of RAM,
with the heap just below and no guard. Every Uno R4 trial matched the
oracle, yet painting the stack at boot and reading the deepest overwritten
word showed the embedded VM writing 484 bytes past the stack's limit and the
live VM 812. Nothing broke only because nothing was using that RAM yet.

The cause was the VM's capability dispatcher: one `match` over every
capability, whose stack frame (664 bytes on Cortex-M4) is sized for its
largest arm, so every pin write paid for the buffers of the network and
storage arms. Splitting the rarely used arms into a separate, non-inlined
function brought the embedded VM within the limit with 108 bytes to spare.
The live VM, with protocol frames on top, still did not fit, so on that
board the benchmark runs on its own painted 2 KB stack and every run reports
its high-water mark; in the final run the deepest use was 680 of 2,048
bytes. A run whose stack reached its limit would be reported invalid.

The ESP32 had the opposite failure: it crashed at boot, because a 12 KB device
structure was built on an 8 KB task stack. It was fixed by making the
constructors `const` and placing the device in static memory.

The lesson we draw is that stack is a board capability like RAM. It should be
recorded with the board's other facts and checked before a VM is started,
not inferred from a host build or from "it works".

## A board that stayed in its bootloader

The Uno R4 WiFi is reflashed by setting a register that tells its
bootloader to stay, over the debug link, then uploading. In about one flash
in a dozen, the register was still set when the board reset after the
upload, and it stayed in its bootloader instead of starting the new
program. That ended one run. The flashing script now clears the register and
resets the board into the program after every upload; 12 of 12 alternating
reflashes then booted, and the final run needed no retries. A further change
clears the register even when the upload fails; on the board, a failed
upload then left the previous program running.

## Integrity of what the board reports

The first version of the harness trusted the serial link. Each text chunk
now carries a hash, and the host uses the boot line (which carries the
clock that converts every timing) only if its hash verifies. The host also
refuses a board line that imitates its own log lines, bounds what it will
buffer, and gives every collection a deadline. Each of these has a test
with a simulated faulty board that fails without the check.

# Open observations

The same interpreter, measured in different builds, runs at different
speeds on two of the three boards. In run a on the ESP32, the embedded VM
was slower than the live VM on `toggle` (5,705 against 5,415 cycles between
effects) but faster on `mix` (6,635 against 6,978). In run c, from a later
commit, the two are equal on `toggle` (5,370 and 5,364), and the embedded
`toggle` effect region fell 13% from run b to run c although the commits
between them did not change the interpreter's loop. Within a run the
spread is a few cycles. The ESP32 and the Pico execute code from external
flash through a cache; the Uno R4 WiFi's RA4M1 runs from on-chip flash and
moved by under 0.5%. Our hypothesis is that where the linker places the
interpreter relative to the cache decides part of its speed. We have not
tested it; placing the interpreter's hot loop in RAM on the ESP32
(`IRAM_ATTR`) and repeating the runs would.

# Limitations

* **One unit per board.** We measured one board of each kind. Unit-to-unit
  variation is not measured.
* **Device-instrumented timing only.** The boards time themselves. An
  external logic analyzer on the pins would confirm the effect timings
  independently.
* **Three small workloads, GPIO only.** The workloads exercise arithmetic,
  pin I/O and delays. Buses (I2C, SPI), interrupts and radio are not
  measured.
* **Ejection accepts a subset.** The ejector refuses programs whose stack
  shape or pin use it cannot prove. Ejected code has no instruction budget:
  a program that loops forever on the VM's budget will loop forever native.
* **VM speed depends on the build on two boards.** On the ESP32 and the
  Pico the interpreter's speed moved by up to 14% between builds (Section
  6), so a single run's VM ratio is one sample of a range. Ejected C did not
  move by more than 1.7%.
* **The yardstick is ours.** We wrote the hand-written C. A different author
  might write faster or slower code.
* **Iteration latency depends on the host and toolchains** (an Apple silicon
  Mac here). It is reported to show the order of magnitude, not as a
  property of the boards.

# Related work

*Interpreters on the board.* Running a high-level language on a
microcontroller and talking to it interactively is long established: Forth
systems did it on small machines decades ago [@rather1993forth], and today
MicroPython, CircuitPython, Espruino, eLua and NodeMCU, uLisp and Toit offer
a prompt or a push-to-run loop over USB serial or Wi-Fi. MicroPython's
`mpremote run` executes a host file on the device without touching flash
[@micropython_mpremote], and Toit's Jaguar reloads code over Wi-Fi in under
two seconds [@toit_jaguar]. Board VM's live mode belongs to this family and
is not new in itself. Several of these systems also ship bytecode inside
firmware: MicroPython freezes precompiled bytecode into the image
[@micropython_manifest] and NodeMCU runs host-compiled Lua from flash
[@nodemcu_lfs]. Board VM's embedded build is the same idea. Their usual cost
is speed: on the ESP32, MicroPython runs hundreds of times slower than C on
signal-processing kernels [@plauska2023esp32], and on a Cortex-M4 checksum
kernel script interpreters are about 600× slower than native
[@zandberg2022femto]. MicroPython's `native` and `viper` emitters
[@micropython_speed] and Espruino's compiled functions [@espruino_compilation]
narrow the gap by generating machine code for selected functions;
Espruino's path in particular goes through C and GCC. In each case the
interpreter remains in the shipped image.

*Sensor-network VMs and ahead-of-time compilation.* Maté and the
application-specific VMs that followed it put compact bytecode VMs on motes
so that networks could be reprogrammed cheaply [@levis2002mate;
@levis2005asvm], and observed that interpretation costs almost nothing when
a node is mostly asleep, as we see on `pulse`. Java-derived VMs for motes
such as Squawk, Darjeeling and TakaTuka moved verification and linking to
the host [@simon2006squawk; @brouwers2009darjeeling; @aslam2010takatuka] and
are one to two orders of magnitude slower than native code
[@reijers2019aot]. To close that gap, Ellul and Martinez compiled bytecode to
native code on the node [@ellul2010ipsn]; Reijers and Shih brought on-node
ahead-of-time compilation to 67% over optimised C [@reijers2019aot], and
CapeVM adds a sandbox at 2.1× [@reijers2018capevm]. Running the same bytecode
either interpreted or compiled ahead of time is therefore prior art. Board
VM differs in where the native code is made: it translates bytecode to C on
the host and lets the platform's C compiler optimise it, with no runtime
left in the image. That likely explains why our ejected programs land
within about 1% of hand-written C, but our programs are small and run
without sandbox checks, so the comparison with sandboxed on-node compilers
is not like for like.

*WebAssembly and eBPF on microcontrollers.* WAMR [@wamr] and wasm3 [@wasm3]
bring a portable bytecode to microcontrollers. WAMR, eWASM and WAIT also
compile it ahead of time, with eWASM within 40% of native C
[@peach2020ewasm; @li2022wait], and wasm2c translates modules to C that
links against a small runtime [@wasm2c]. WARDuino adds safe live code
updates and remote debugging to a WebAssembly VM on the ESP32
[@gurdeepsingh2019warduino; @lauwaerts2024warduino]; it is the closest
academic counterpart to our live mode. A WARDuino-plus-wasm2c pipeline
could in principle give "live, then native" for one module; we found no
work that builds and measures such a pipeline, or that checks the
translated program against the live one. Femto-Containers run rBPF
functions inside RIOT after a pre-flight check of every instruction and
jump target, and measure rBPF at 77× and WebAssembly at 37× slower than
native on a Cortex-M4 [@zandberg2022femto]. Static TypeScript shows that a
statically typed bytecode VM can come within 5–6× of its own native back
end [@ball2019sts]. Our 21–31× is therefore typical of interpreters, not a
floor; superoperators and superinstructions are the standard ways to shrink
it [@proebsting1995superoperators; @ertl2003jilp].

*Host-driven control and admission.* Firmata and Johnny-Five keep the
program on the host and send pin operations to resident firmware; the board
answers a capability query listing the modes each pin supports
[@firmata_protocol; @johnnyfive]. Checking code before it runs has a long
history on small devices: Java Card verifies applets [@leroy2002javacard],
CapeVM performs most of its safety checks at load time
[@reijers2018capevm], and Femto-Containers verify a program before its first
run [@zandberg2022femto]. Board VM's admission of a program against the
capabilities a board advertises combines these two ideas; we claim neither
as new.

*What is different.* As far as we found, no prior system uses one bytecode
both for an on-board live loop and as the input to an ejection that
produces C with no VM, and then checks the ejected program against the live
one effect by effect on real boards. Our contribution is that combination
and its measurement on three instruction sets, not any one of its parts.

# Reproducing this experiment

**Hardware.** An ESP32 DevKit V1, an Arduino Uno R4 WiFi and a Raspberry Pi
Pico, each on USB; nothing attached to the pins. A host with macOS or
Linux.

**Software.** The repository at commit `0bf2f51b9c4`. Rust 1.100.0 (host and
Cortex-M), the Xtensa Rust toolchain 1.100.0, the Arduino ESP32 core 3.3.13,
the Arduino Renesas core, arduino-cli 1.3.1, picotool 2.3.1 and Python 3.
Exact versions and lockfile hashes of every run are in its
`environment.txt`.

**Steps.** `code/fixtures/board-vm/esp32-bench/README.md` gives the
commands. In short: back up each board's flash (the README gives the command
per board), then for each board run
`bench.py <board> <port> <run-dir>`, `record_env.sh <run-dir>` and
`analyze.py <run-dir>`, and finally `compare.py` over the three runs. A full
run took 6 minutes on the Pico, 17 on the Uno R4 WiFi and 23 on the ESP32.

**Published evidence.** For every run: the raw board output of every trial,
the host log, `meta.json` (commit, uncommitted files, retries, status),
`environment.txt` and the analysis. Board serial numbers and MAC addresses
are redacted from the published copies.

# Conclusion

The live loop and the shipped firmware can be the same program. On three
boards with different instruction sets, every trial of the live VM, the
embedded VM and the ejected C produced the same effects as the reference,
and ejected C was as fast and as small as C written by hand. What the live
loop costs is speed while developing: 21–32× on tight loops, nothing when
the program waits. What it buys is an edit-to-board time of milliseconds
instead of seconds. The failures we found on the way, a silently
overflowing stack and a board stranded in its bootloader, passed every
functional test; stack, like RAM, is a capability a board must report and a
VM must respect.

# References {.unnumbered}

::: {#refs}
:::
