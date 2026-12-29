## [Unreleased] - a clock probe, and AGT0 is not restarted (#24266)

- Fixed: the boot clock check no longer restarts an AGT0 it found running.
  The forced stop had already reset its counter, and its period cannot be
  read, so it was being restarted with a guessed one. It is now left stopped,
  its underflow and compare flags cleared. `MR2` is cleared before `MR1` is
  written, and `TCSTF` is awaited before the counter is read.
- Added: `uno-r4-clock-probe`, which reports `SCKSCR`, `SCKDIVCR` and `OFS1`
  over the USB bridge's serial port and as blinks, for a board the check
  refuses.
- Fixed: the package `BUILD` linked a debug UART server that no longer fits
  in flash (since the runtime's inlining changes). The release build of the
  same image, which was already there, replaces it.
- Tests: every file in `src/bin` except the two named host tools is an image,
  and the required calls must be whole statements of `main`, so a comment or
  `let _ =` no longer passes. A first run of a shared test stub waits out
  Linux's "text file busy".
