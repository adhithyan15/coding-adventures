---
category: Rust
---

# A match dispatcher's stack frame is sized for its largest arm, and on a 1 KB microcontroller stack an unmeasured VM overflows silently

The Board VM ran correctly on an Arduino Uno R4 WiFi for every trial, yet it
was writing far below its stack. The Renesas core gives the main stack 1 KB at
the top of RAM, with the heap just below it, and the Cortex-M4 has no guard
for it, so an overflow corrupts memory instead of faulting. It worked only
because nothing was using the RAM it overwrote.

Painting the stack at boot and reading the deepest overwritten word after the
runs showed the embedded VM 484 bytes past the limit and the live VM 812.
`-Zemit-stack-sizes` for `thumbv7em-none-eabihf` (nightly, `-Zbuild-std=core`)
found the main cause: `Runtime::call`, one `match` over every capability, had
a 664-byte frame. A Rust function gets one frame sized for its largest arm, and
the I2C, SPI, storage and network arms hold byte buffers, so every GPIO write
paid for a TCP read's buffers.

The fix moved the GPIO and time arms into `call` and everything else into
`call_extended`, marked `#[inline(never)]`, so that frame exists only while one
of those capabilities runs. The embedded VM then fit with 108 bytes to spare;
the live VM (protocol endpoint frames on top) was still 220 bytes over, so the
bench runs on its own painted 2 KB stack and reports its use in every run.

The same week, the ESP32 crashed at boot because a 12 KB device value was
built on an 8 KB task stack (fixed by making the constructors `const fn` and
placing the device in a `static`). Both came from treating stack as free.

What to do:

- On any board, measure stack use; do not infer it from a host run or from
  "it works". Paint the stack (or the whole gap below it) at boot and report
  the high-water mark with the run's other evidence. An overflow on a board
  without a guard page does not fail; it corrupts.
- When an interpreter or dispatcher is one big `match`, check its frame with
  `-Zemit-stack-sizes` on the smallest target. Keep the hot arms in a small
  function and move arms with buffers or many locals behind an
  `#[inline(never)]` call.
- A board's stack size is a machine capability, like its RAM: record it with
  the board's other facts and refuse to start a VM that does not fit.
