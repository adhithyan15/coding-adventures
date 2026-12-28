---
category: Compiler / VM / language pipeline
---

# On a flash-cached microcontroller, speed-optimised builds and RAM-resident code can make an interpreter slower: measure each change on the board

**What happened.** Profiling Board VM's interpreter against MicroPython on
an ESP32 (2026-12-28), two changes that "obviously" speed an interpreter up
were measured on the board, one at a time, with the bench's cycle-counter
traces. Building the Rust runtime at opt-level 3 did help the old code
(5,654 to 3,639 cycles per GPIO write in the `toggle` loop). But after the
real fix (eight-byte stack slots and an inlined decoder) the same switch
made it slower: 1,729 cycles at the size-optimised default, 2,150 at
opt-level 2 and 3,292 at opt-level 3. Placing the hot loop in IRAM, as
MicroPython does on the ESP32, was also slower (1,990), and keeping the
loop's cursor in locals instead of behind `&mut` was slower too (1,746 vs
1,638).

**Why.** The ESP32 runs code from flash through a small cache, loads its
constants with `l32r`, and has a windowed register file; code size, literal
placement and call depth change the cost in ways a desktop benchmark
cannot show. The host microbenchmark of the same loop barely moved when the
stack values shrank from 36 to 8 bytes, while the board took a third off.

**What to do.** Treat every interpreter or build-flag change as a
hypothesis and measure it on each target board with the bench's traces
(`exp.sh`-style: build, flash, five trials, median gap), keeping a table of
every variant, including the ones that lost. Do not port another
project's tricks (opt-levels, IRAM attributes) without measuring them in
this code base, and do not infer board results from host timings.
