## [0.1.0] — first release

### Added

- `Hub`: bounded, pull-based publish/subscribe with `DropOldest` and
  `DropNewest` rings, loss announced as `Lagged` where it happened, and ids
  that go stale with their subscription (EVT00).
- `Retained`: the latest state and the sequence number it covers.
- Properties EH-P1 to EH-P7 with mutants, a fault matrix over subscriber
  behaviours, a model-based fuzz target and hostile inputs.
