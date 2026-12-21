---
category: Rust
---

# A TopGpu built from new() stays in reset after seek, so release it before seeking or the chip freezes at its reset values

**What went wrong.** `TopGpu::new` leaves the chip in reset (`rst_n = 0`), and `TopGpu::seek`
only writes the `h`, `v` and `f` flip-flops. The first renderer draft seeked a fresh harness
and captured 830 clocks. Every pin stayed at `0x88` (both sync pins inactive, colour 0): no hsync
pulse, no vsync pulse, and no error, so the line recovery reported `HsyncOffset { found: None }`
far from the cause.

**The fix.** Call `release()` before `seek()`. The G1-06 tests already do this (`gpu.release()`
precedes every seek-based line), and the renderer's `seek_before_frame` helper now does it in
one place, which the VCD trace also calls. A test that seeks a fresh harness and asserts a
hsync pulse in the capture would have failed at once.
