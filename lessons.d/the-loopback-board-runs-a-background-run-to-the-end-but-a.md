---
category: Testing & coverage
---

# The loopback board runs a background RUN to the end but a device runs one slice

**What went wrong.** `board-vm-session` sends `run` with the BACKGROUND_RUN flag. `sim://` runs the whole budget, so every test saw `halted`. `board-vm-device` runs at most 13 instructions per frame and answers `running`, continuing only if the firmware polls.

**The fix.** `run <id> <budget> foreground`, tested against `board-vm-device` itself.

**What to do differently.** Test run semantics against the device dispatcher, not only the loopback board.
