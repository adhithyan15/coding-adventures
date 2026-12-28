---
title: "From Interactive Bytecode to Standalone Firmware on ESP32"
subtitle: "The Board VM deployment workflow"
date: "Working manuscript · December 2026"
geometry: "margin=0.83in"
fontsize: 11pt
colorlinks: true
linkcolor: teal
urlcolor: teal
secnumdepth: 2
---

## Abstract {.unnumbered}

Board VM uses one bytecode representation for interactive development and standalone microcontroller firmware. An application can run in a resident interpreter, boot with its bytecode embedded alongside the interpreter, or be compiled to native code through a target-specific admission and lowering step. We evaluate this workflow on an ESP32 DevKit V1. One finite GPIO program produces the same observed output in all three deployment modes, and a separate Blink program runs over both USB-UART and Bluetooth Low Energy. Four host-language examples generate identical bytecode for a timed GPIO status indicator. In a computation and GPIO feedback benchmark, the generated and hand-written native workload functions compile to the same 67 Xtensa machine-code bytes and produce matching traces. Median execution takes 0.3885 ms in either native build, 11.074 ms in the baseline interpreter, and 6.1555 ms after a VM stack optimization. Experimental adapters for two other microcontrollers exercise the same runtime and host sequence. The results identify where a portable development loop can carry into native deployment and which costs remain workload dependent.

# Introduction

A developer exploring an embedded application wants a short edit-run-observe loop. A deployed device needs a program that starts from power-on, uses the intended peripherals, and stays within its resource budget. Board VM connects those stages through a small, typed program representation. The developer can upload that program to a microcontroller for interactive testing and carry it into a standalone build. One deployment embeds the bytecode with the interpreter. A second lowers admitted operations to the target's native code and hardware providers.

Our primary question is whether a particular program can keep its observable hardware behavior while moving among those paths on ESP32. We also ask what changes in timing and memory, and how much of the workflow can be reused when the board or transport changes. We address these questions through a matched cold-boot experiment, two instrumented performance workloads, and a cross-adapter qualification test. The comparative measurements use ESP32 DevKit V1 throughout.

# System design

## One program, three deployment paths

A host-language SDK describes operations to a shared compiler or builder. The result is a BVM1 module, whose typed operations include versioned capability calls. The protocol exposes discovery, upload, execution and supervision to the host. The same bytecode is the input to three deployment paths.

| Mode | Artifact and execution |
|:----------------|:-------------------------------------------------------------|
| Live VM | The host uploads the module and starts it in the resident interpreter. The module runs on the board. |
| Embedded VM | The firmware contains the exact module and the interpreter. A boot entry starts the module without a host. |
| Native ejection | The compiler admits the module for a target, lowers supported operations to native code and provider calls, and verifies the linked image. Startup runs the application directly. |

Ejection has two obligations in the tested scope. The program must use effects the target and compiler accept. The verified linked image must contain the expected operations and hardware arguments. For the native GPIO and timing trials, the emitted code was compiled with size optimization, audited in the linked image, and reconstructed byte-for-byte into the application binary that the programmer writes. [Deployment contracts](https://github.com/adhithyan15/coding-adventures/pull/23919)

## Capability and provider boundaries

The bytecode asks for operations such as GPIO output and sleep by capability ID. The board profile describes possible resources, and deployment binds a logical resource to a concrete pin or peripheral. The firmware reports the operations and versions it exposes. Hardware adapters implement the effects. The shared endpoint owns protocol semantics and error handling, while the transport provider owns link I/O and framing. A new board can supply its profile and adapter without introducing a source-language or board-name condition in the common execution loop.

These boundaries permit hardware-free testing. A fixture can supply an injected byte stream and a recording GPIO or time provider while exercising the real host, bytecode loader, and runtime. A production target build and a physical run provide additional evidence. We report those three kinds of results separately. [Board-port contract](https://github.com/adhithyan15/coding-adventures/issues/21720) · [Fake transport qualification](https://github.com/adhithyan15/coding-adventures/pull/23992)

## Experimental setup

The physical reference is one classic ESP32 DevKit V1 with an ESP32-D0WD-V3 rev. 3.1 and 4 MiB of flash. Native builds use Arduino ESP32 core 3.3.13. The test host was an arm64 Mac. Functional tests use programmer receipts, protocol logs, and operator observations. Timed trials use firmware traces and the device clock. The records identify image variants, observed failures, and recoveries. [Experiment record](https://github.com/adhithyan15/coding-adventures/issues/23997)

# Behavior across deployment modes

## Matched program from live development to cold boot

The matched input is a 22-byte module that configures GPIO2, writes HIGH, and halts. Its CRC32 is `0x5AD651B8`. In the live run, the BLE upload receipt matched the module and the VM halted after seven instructions with zero open handles. The operator saw the blue LED turn on and remain lit.

The embedded-VM application contained one exact copy of the module at app offset `0x1CD40`. The native application was lowered from the same module. The image verifier checked the linked GPIO arguments and rejected wrong-level and swapped-image controls. Each application was written at flash offset `0x10000` with programmer verification. On separate cold boots from USB wall power with the Mac disconnected, both showed the same steady LED state. The interactive image was subsequently restored and rechecked. The native app was 256,688 bytes and the embedded-VM app was 1,159,120 bytes. These are whole images with different contents and build features. The controlled memory comparisons below use matched instrumented workloads. [Matched deployment evidence](https://github.com/adhithyan15/coding-adventures/issues/23997#esp32-physical-results)

## The same Blink module over two links

A separate 36-byte GPIO2 Blink module with CRC32 `0x373CC204` ran through USB-UART and BLE GATT. The host used the same logical upload and execution operations on each link. In a delivery test, a disk-backed host queue kept the module while the ESP32 was absent. A fresh worker uploaded it to RAM after reconnection over BLE, and an explicit RUN started Blink. The operator saw it blink and then stop. The delivery receipt establishes reception in RAM. The execution, persistent installation, and power-on tests have independent evidence.

## Four authoring languages, one status indicator

Python context management, a Ruby block, a JavaScript callback, and a typed C# lambda each constructed the same three-pulse sequence through a shared pulse-plan compiler. They emitted byte-identical 73-byte modules with CRC32 `0x1EC29E64`. Each ran in a distinct live ESP32 session and halted after 35 instructions with zero open handles. The canonical module also passed native admission. The corresponding linked image check verified all six write-and-delay pairs and rejected a one-millisecond change to the first dwell. The result covers the pulse authoring API and its bounded operation set. [Authoring and deployment evidence](https://github.com/adhithyan15/coding-adventures/issues/23997#esp32-physical-results)

# Execution costs on ESP32

## Delays dominate the status indicator

The status sequence alternates HIGH for 120, 360, and 600 ms with LOW for 280, 160, and 240 ms. Twelve runs per mode reproduced all six GPIO readbacks in order, using the same GPIO and delay routines, timer, and trace buffer. The elapsed region runs from the first write to the final delay return. The transition gap measures the interval from one delay's return through the next GPIO write.

| Metric | Live VM | Ejected native |
|---|---:|---:|
| Median elapsed interval (ms) | 1,759.467 | 1,759.945 |
| Median transition gap (µs), 60 per mode | 6 | 2 |
| Application flash (bytes) | 318,976 | 280,736 |
| Static DRAM (bytes) | 34,316 | 22,396 |

The nominal 1,760 ms dwell dominates elapsed time. Native ejection reduced the measured transition gap and the application and static-memory footprints for these instrumented builds.

## Feedback loop exposes interpretation cost

The second workload runs 256 steps of an unsigned 32-bit recurrence. Each step multiplies the state, adds a constant and a physical GPIO sample, and chooses the next output from the high bit of the new state. Initialization and cleanup set GPIO2 LOW. The 82-byte module uses a bench-local arithmetic extension. The ejected and independently hand-written C++ builds share the ESP32 toolchain, `-Os` settings, GPIO hooks, and trace instrumentation.

Each baseline configuration ran 30 times. All traces matched 256 samples, 258 writes, the final LOW, and result `0x7F2447C3`. The live VM halted after 5,906 instructions with zero open handles. Both native workload functions compiled to the same 67 linked Xtensa machine-code bytes and used the same hooks and constants. The two complete application binaries have distinct digests.

| Metric | Baseline VM | Optimized VM | Ejected C++ | Hand-written |
|---|---:|---:|---:|---:|
| Median elapsed interval (ms) | 11.074 | 6.1555 | 0.3885 | 0.3885 |
| Application flash (bytes) | 320,464 | 320,928 | 280,864 | 280,864 |
| Static DRAM (bytes) | 34,204 | 34,364 | 22,284 | 22,284 |

The elapsed region includes GPIO setup, the workload, and trace writes. The baseline range was 11.072–11.095 ms and each native range was 0.388–0.391 ms. Baseline free internal heap before a run was 234,764 bytes versus 246,684 bytes for either native build. Observed peak task stack use was 1,964 versus 1,580 bytes. [Benchmark record](https://github.com/adhithyan15/coding-adventures/issues/23997#controlled-benchmarks-on-the-same-esp32)

## Interpreter profiling and optimization

Twenty additional runs with cycle probes showed that stack and integer handlers accounted for 71.4% of cycles captured in the six measured outer scopes. Examination of the linked scalar pop path found a copy of a 36-byte tagged value. Splitting the operand stack into 8-byte scalar cells and separate byte-payload storage removed that copy from scalar pops and preserved the public value and wire formats.

Thirty fresh unprofiled runs per VM image matched the native GPIO trace and final state. The change reduced median runtime by 44.4% while adding 464 bytes of application flash and 160 bytes of static DRAM. The optimized VM took 15.8 times as long as the native builds for this loop. The comparison excludes runs with cycle probes. This separates a useful reduction in live execution cost from the larger benefit of native compilation on a compute-heavy workload. [Optimization evidence](https://github.com/adhithyan15/coding-adventures/issues/23997#controlled-benchmarks-on-the-same-esp32)

# Experimental portability

To exercise the adapter boundary, a hardware-free test uses the real ESP32 DevKit V1, Uno R4 WiFi, and RP2040 Pico adapter types with injected GPIO and time. The same host sequence discovers each board, runs identical timer bytecode, then runs bytecode produced by one Blink builder with the profile's LED binding. The independent expected traces identify GPIO2, D13, and GP25 respectively. All three paths report zero open handles after STOP.

The two experimental ports have separate physical witnesses. The Uno R4 WiFi ran live USB Blink and an embedded-VM cold boot from wall power. One later STOP replay stopped the toggling while the LED remained lit, even though the report said zero handles. The Pico ran live USB CDC Blink, went dark after STOP, and ran the embedded module from wall power. Both exposed integration work that flashing alone could miss, including USB handoff or CDC initialization. These ports support the portability argument. The quantitative comparison and shipping qualification use ESP32. [Experimental port results](https://github.com/adhithyan15/coding-adventures/issues/23997#experimental-portability-and-qualification)

# Limitations and next experiments

The quantitative results come from sequential runs on one ESP32 and two workloads. The device clock and readbacks describe an instrumented software path. External signal capture would validate electrical edge timing. A wider evidence base needs multiple units, cold-boot repetition, and more native operations. The compact stack improves this loop, and the matched native code is a result for this workload and toolchain.

The next application should combine sensor input, display or actuator feedback, and durable local state under injected faults. An ESP32 qualification would compare the same effects live, embedded, and native through missing peripherals, dropped links, power interruptions, and restart. Physical power-cut results and a broader device-language compiler remain separate milestones. [IoT and recovery experiments](https://github.com/adhithyan15/coding-adventures/issues/23991)

# Related work

Firmata provides host-driven hardware operations, and MicroPython provides interactive execution on a microcontroller. WARDuino and WebAssembly Micro Runtime bring WebAssembly execution to embedded targets, with ahead-of-time compilation available in WAMR. Board VM studies an interactive-to-native workflow through versioned hardware operations and a small shared program representation. The evaluation compares concrete execution paths inside this system. [Firmata](https://github.com/firmata/protocol) · [MicroPython REPL](https://docs.micropython.org/en/latest/reference/repl.html) · [WARDuino](https://conf.researchr.org/details/mplr-2019/mplr-2019-papers/3/WARDuino-A-Dynamic-WebAssembly-Virtual-Machine-for-Programming-Microcontrollers) · [WAMR](https://wasm-micro-runtime.github.io/wamr.dev/)

# Reproducibility record

The public experiment issue records module identities, flash layouts, benchmark definitions, sample counts, observations, and known limitations. The source checkpoint links below capture the corresponding implementation slices. They do not constitute an independently runnable release of the complete measurements. That release will need the exact build and instrumentation inputs, environment pins, scripts, and the approved raw traces.

| Evidence | Public record |
|:----------------|:-------------------------------------------------------------|
| ESP32 benchmarks | [Results and scope](https://github.com/adhithyan15/coding-adventures/issues/23997) |
| Port contracts | [Merged specification](https://github.com/adhithyan15/coding-adventures/pull/23919) |
| Fake ESP32 links | [Qualification fixture](https://github.com/adhithyan15/coding-adventures/pull/23992) |
| Capability discovery | [Rust callable selection](https://github.com/adhithyan15/coding-adventures/pull/23993) |
| Firmware audit | [Embedded boot fixture](https://github.com/adhithyan15/coding-adventures/tree/warehouse/board-vm-esp32-embedded-6bbea530-2c17-45da-9494-806ca6fac083/code/fixtures/board-vm/esp32) · [Native audit fixture](https://github.com/adhithyan15/coding-adventures/tree/warehouse/board-vm-esp32-native-aeb41193-8efa-45da-9494-806ca6fac083/code/fixtures/board-vm/esp32) |

# Conclusion

On ESP32, one finite program retained its observed GPIO result across interactive execution, embedded boot, and native ejection. The richer trials show two distinct outcomes. Programmed waits dominate total time in the status indicator, while repeated arithmetic and GPIO calls expose interpreter overhead. For that feedback loop, the ejected workload and a direct implementation compile to the same machine code. Together with the experimental adapter trials, these results establish a concrete path from interactive bytecode development to target-specific firmware and define the tests needed to extend it.
