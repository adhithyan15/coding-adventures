## Unreleased: refused run releases its pin

### Fixed

- A test of a refused run did not expect the `gpio_close` that the release at
  the end of a run (BVM22) now reports.
