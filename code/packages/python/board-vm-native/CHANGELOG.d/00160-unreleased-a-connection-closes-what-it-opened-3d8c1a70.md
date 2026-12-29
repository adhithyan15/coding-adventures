### Fixed

- `Connection` has `close()` and is a context manager. It closes only a
  transport it built. `flash` and port rediscovery close that transport first,
  so the tool gets the port and the next call opens the current one; a session
  from `connection.session()` follows.
