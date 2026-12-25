## [Unreleased]

### Added

- `EffectfulStateMachine::without_trace` stops the machine keeping a copy of
  every step, so a wrapper's memory no longer grows with its input (#23015,
  CWE-770). Recording stays on by default for direct users.

