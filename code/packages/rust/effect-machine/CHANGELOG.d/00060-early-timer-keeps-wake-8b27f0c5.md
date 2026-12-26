### Fixed

- `run_blocking`: when `Driver::wait_until` gave up early, the wake-up was
  already consumed, so a machine that had asked once never heard from the clock
  again and the run reported `Idle`. It now stays pending until the clock
  reaches it (bounded by the step budget).
