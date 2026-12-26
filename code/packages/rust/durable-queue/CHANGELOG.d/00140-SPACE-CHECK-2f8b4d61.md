## [Unreleased] — space is checked against what is held

### Fixed

- The space calculation counted a 32-byte segment header; record-log's is 40,
  so up to 8 bytes per segment could be promised that did not exist.
- `open` checked only the empty-queue promise. With a smaller reserve or larger
  limits than the log was written with, it opened and failed later, part way
  through a compaction. It now refuses with `QueueError::NoRoom`, writing
  nothing. `publish` uses the same calculation, so lowered limits cannot make
  it over-promise.
