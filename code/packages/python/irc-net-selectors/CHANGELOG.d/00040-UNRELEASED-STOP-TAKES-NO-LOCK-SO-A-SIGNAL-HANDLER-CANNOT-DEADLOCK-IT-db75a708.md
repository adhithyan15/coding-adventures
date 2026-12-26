## Unreleased — stop() takes no lock, so a signal handler cannot deadlock it

### Fixed

- The stop request is a plain bool instead of a `threading.Event`. A `stop()` from a signal handler that interrupted `set()` or `clear()` waited for a lock its own thread held (CWE-364, CWE-833, #23281).
- A failure while setting up the selector no longer leaks it or leaves a stale stop request.
