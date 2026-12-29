---
category: Testing & coverage
---

# Closing the ESP32 DevKit's serial port on macOS resets the board, so a later open sees a fresh boot

**What happened.** The BVM21 WebAssembly sweep (2026-12-28) asked each
board for its facts (`#I`, via a new `bvm-bench info`) after a cell's
trials, to catch a stack that had run out. On the ESP32 DevKit V1 every
"after" record matched the boot record exactly, `free_heap` included,
although the runtimes had allocated kilobytes. Within one open session a
trial lowered `free_heap` by 13 KB; after closing and reopening the port it
was back at the boot value, and no `#BVMRESET` chunk was seen because the
board rebooted while nobody was listening.

**Why.** macOS drops DTR and RTS when the last handle on the port closes
(HUPCL), and the DevKit's auto-reset circuit turns that into a pulse on EN.
Setting `dtr=false rts=false` after opening does not help: the reset
happens on close. `collect` never noticed, because it resets the board on
purpose (`#R`) before every run.

**What to do.** Treat any query that opens the ESP32's port anew as
talking to a freshly booted board. Ask for state that must describe a run
in the same session as the run, or not at all (the sweep now asks only on
the Uno R4, whose bridge does not reset on close, and the only board whose
facts carry stack marks). Before trusting an "after" measurement, check
that it differs from "before" where it must.
