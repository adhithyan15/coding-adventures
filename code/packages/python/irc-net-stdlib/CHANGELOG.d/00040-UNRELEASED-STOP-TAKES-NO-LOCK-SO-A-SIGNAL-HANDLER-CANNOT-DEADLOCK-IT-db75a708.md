## Unreleased — stop() takes no lock, so a signal handler cannot deadlock it

### Fixed

- The stop request is a plain bool instead of a `threading.Event`. A `stop()` from a signal handler that interrupted `set()` or `clear()` waited for a lock its own thread held (CWE-364, CWE-833, #23281).
- `stop()` reads the listener once, and an exiting `run()` closes the listener when a stop was requested (CWE-367).
