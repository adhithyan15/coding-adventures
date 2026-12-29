## Unreleased — lifecycle tests follow the in-run release

- BVM22 migration step 1. A background slice that faults now releases inside
  the runtime, so the custody tests fail two closes (the run's own release and
  the server's `stop_and_reset`) to reach `CleanupPending`, and expect the
  background error to be `CleanupFailed` at the fault's offset. A background
  run that halts without keep reports no open handle and an empty stack. No
  change to the server.
