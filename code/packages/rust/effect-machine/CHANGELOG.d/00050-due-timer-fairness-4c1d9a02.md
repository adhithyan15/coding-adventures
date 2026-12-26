### Fixed

- `run_blocking`: a machine that asked to be woken "now" on every turn kept its
  own effects from ever being performed. A due timer and a waiting effect now
  take turns, also across calls with a small step budget.
