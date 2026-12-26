### Fixed

- An interferer period or slot of 2^63 ns or more is refused; huge ones used to
  overflow.
- A fault rule counts as fired only when it changed something. `Delay` and
  `Copies` now apply to a frame held by `Reorder`. `Delay(0)` and a
  `Reorder` deadline of 0 are refused.
- The work of one reception is a sorted-edge sweep, not quadratic; it is capped
  (`LimitReached(Intervals)`) and counted against the event budget.
- `Airtime::of` saturates.
