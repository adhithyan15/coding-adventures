# BVM21 — Board VM against on-board language interpreters

**Status:** draft protocol, not yet run. Extends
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

Boards: ESP32 DevKit V1 and Raspberry Pi Pico for MicroPython (both have
official ports); Espruino on the ESP32, and on the others only if an
official build exists (to be checked). The Uno R4 WiFi only where an
official port exists.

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

## Dependencies to obtain (needs owner approval before download)

* MicroPython source (and the submodules its ESP32 and RP2040 ports need).
* ESP-IDF at the version that MicroPython release requires (ESP32 port).
* The Pico SDK (MicroPython submodule) and a current arm-none-eabi GCC.
* Espruino source, or for the quick tier the official prebuilt images.

## Risks

* The fair tier changes the interpreters' builds (one added module). That is
  stated, and the module only records; it does not change the interpreter.
* Idiomatic code differs between languages; we publish every workload
  source so readers can judge whether one side was written unfairly.
* MicroPython's `viper` gives up Python semantics for speed; it is reported
  as a variant, not as "MicroPython".
