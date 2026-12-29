## Unreleased: shared sim closes on panic

### Added

- `sim::SharedSim`: the board behind a lock, for a host language with threads.
  A call that panics closes the board before the lock is let go, and a
  poisoned lock reads as closed. The Python and Ruby extensions use it.
