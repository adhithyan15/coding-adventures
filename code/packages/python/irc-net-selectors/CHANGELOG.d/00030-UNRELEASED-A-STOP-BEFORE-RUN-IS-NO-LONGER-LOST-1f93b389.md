## Unreleased — a stop() before run() is no longer lost

### Fixed

- `SelectorsEventLoop.run()` no longer clears the stop request when it starts. A `stop()` made before or during startup, for example by a SIGTERM handler, now makes `run()` return instead of being dropped (CWE-364, #23281).

### Changed

- The request is cleared as `run()` returns. A `stop()` made while no run is active is kept and ends the next `run()` at once.
