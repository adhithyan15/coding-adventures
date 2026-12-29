## Unreleased: a failed tool raises

### Fixed

- `flash` raises `subprocess.CalledProcessError` when an injected runner returns
  a failed result instead of raising.
