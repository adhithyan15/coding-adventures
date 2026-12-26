### Fixed

- One crash during a compaction of a full log left `compact` answering `Full`
  for good: the next `open` started a segment from the reserve to remember
  sequence numbers. `open` no longer starts segments; every segment header
  carries the highest number issued when it was written.
- A salvage that reused an earlier mark could forget higher numbers in segments
  it then dropped.
- Salvage of a damaged last segment holding no good record now reuses its room.

### Changed

- **On-medium format version 2**: the segment header is 40 bytes and has
  `lsn_floor`. The crate is unreleased, so version 1 is not read. The largest
  `max_record` is 8 bytes smaller again (rounded to the write unit).
- Numbers passed to `SnapshotSource::placed` by a compaction that did not
  complete may be issued again if the process dies once more before anything
  is written. Those positions were never valid.
