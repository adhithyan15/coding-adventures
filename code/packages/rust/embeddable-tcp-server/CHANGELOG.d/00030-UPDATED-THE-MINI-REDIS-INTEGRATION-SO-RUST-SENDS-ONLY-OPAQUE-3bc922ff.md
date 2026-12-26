- Updated the Mini Redis integration so Rust sends only opaque TCP byte jobs
  and writes opaque byte frames. The Python worker owns RESP framing,
  per-stream selected database state, and RESP response assembly.
