## Unreleased guarded machines are refused

### Added

- `TokenizerError::UnsupportedGuard`.

### Security

- `push` and `finish` refuse a machine with a guarded transition. The compiled
  dispatch table cannot ask a guard evaluator, so running it would take every
  guarded edge unconditionally (#24140).

