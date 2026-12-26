### Added

- `Recovery::salvaged` and segment header flag 4 (`SALVAGED`). A salvaged log
  stays marked, across crashes, opens and compactions, until the caller's next
  `append` is durable (DQ00).

### Changed

- `open_salvage` writes and syncs the flagged header before it erases or
  discards anything. It therefore needs one erased segment whenever the log is
  damaged, and answers `Full`, changing nothing, without one.
