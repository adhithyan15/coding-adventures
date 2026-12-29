## Unreleased: a failed tool raises

### Fixed

- `flash!` and `eject_blink!` raise `CommandError` when an injected runner
  returns a failed result instead of raising.
