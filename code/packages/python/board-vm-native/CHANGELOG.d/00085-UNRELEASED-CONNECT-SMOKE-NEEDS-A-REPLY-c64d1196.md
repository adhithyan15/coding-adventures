## Unreleased: connect smoke needs a reply

### Fixed

- `connect(..., smoke=True)` raises when a smoke step has no reply read, as
  over a write-only transport or a serial connection given no transport. It
  used to pass, having tested nothing (#24268).
