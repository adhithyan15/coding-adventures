## 0.1.0 — disabled agent refusal vector

### Added

- Add the schema 1 `act.agentRefusal: "disabled"` outcome for one exact
  invoke of a uniquely named disabled node. The runner normalizes it before
  dispatch and accepts `DriveError::RefusedDisabled` only from the selected
  agent step or its pending polls, then observes and compares both modes.
- Add the shared disabled invoke vector and focused parser and runner checks for
  invalid constraints, generic refusal, typed refusal from a poll, effect
  leaks, and ambiguous observations.
