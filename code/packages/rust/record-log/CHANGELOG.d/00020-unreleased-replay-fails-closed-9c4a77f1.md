### Fixed

- A medium that changed while being opened or read could make `open` silently
  skip an acknowledged record, or deliver a payload other than the one whose
  checksum passed. Replay now answers `Corrupt`, and every delivered payload is
  checked as read. Found by `durable-queue`'s bit-flip matrix.
