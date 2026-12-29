## Unreleased: sim panic closes the board

### Security

- A panic in a `sim://` board now closes it before its lock is let go, so a
  thread already waiting for it cannot use a half-changed board.
- `sim_panic_probe` is built only with the `panic-probe` cargo feature, which
  the tests enable; a release build does not have it.
