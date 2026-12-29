## Unreleased — the loopback board releases as the device does

- BVM22 migration step 1. The loopback board passes the run's
  `RunEnd { background, keep }` to the runtime, releases a paused background
  run before a new `RUN` or `PROGRAM_BEGIN`, and maps `CleanupFailed` and
  `CleanupPending` to `ERROR_BOARD_FAULT`, "resource cleanup failed". Its
  `FakeHal` implements the new release methods. The observer test now expects
  a foreground budget stop to leave no handle and an empty stack.
