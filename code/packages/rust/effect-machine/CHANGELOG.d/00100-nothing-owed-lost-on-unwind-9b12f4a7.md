### Fixed

- A panic caught by the host could drop an in-doubt report and let the next run
  end `Idle`: in the driver's clock right after `perform`, in `Driver::event`,
  or in `Machine::handle`. The report now stays owed until `handle` returns, and
  each event stays until its delivery returns.
- A panic in `wait_until` dropped the wake-up. It now stays owed until the
  machine has handled the timer.

### Changed (breaking)

- `Driver::event` takes `&Event`. Adds `Outbox::queued_effects`.
