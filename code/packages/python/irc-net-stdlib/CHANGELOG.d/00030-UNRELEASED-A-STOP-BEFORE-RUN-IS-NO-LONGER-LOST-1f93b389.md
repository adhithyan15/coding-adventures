## Unreleased — a stop() before run() is no longer lost

### Fixed

- `StdlibEventLoop.run()` no longer overwrites a stop request made before it started. Such a `stop()`, for example from a SIGTERM handler, now makes `run()` close the listener and return without accepting (CWE-364, #23281).

### Changed

- The request is consumed as `run()` returns. A `stop()` made while no run is active is kept and ends the next `run()` at once.
