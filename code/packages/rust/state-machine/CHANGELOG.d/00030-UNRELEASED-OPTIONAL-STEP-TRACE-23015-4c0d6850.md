## [Unreleased] - optional step trace (#23015)

### Added

- `EffectfulStateMachine::without_trace` stops the machine keeping a copy of
  every step, and frees any already held, so a wrapper's memory no longer grows
  with its input (CWE-770). `process` still returns each step. Recording stays
  on by default for direct users.

