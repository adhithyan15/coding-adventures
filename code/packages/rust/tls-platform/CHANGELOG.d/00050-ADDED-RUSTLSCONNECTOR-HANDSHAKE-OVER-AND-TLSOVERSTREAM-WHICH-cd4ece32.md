- Added `RustlsConnector::handshake_over` and `TlsOverStream`, which run the
  handshake and all later I/O over a caller-supplied `Read + Write` transport,
  so a caller can supervise every socket call (for example to enforce a total
  deadline, which per-read timeouts cannot; #22149).
