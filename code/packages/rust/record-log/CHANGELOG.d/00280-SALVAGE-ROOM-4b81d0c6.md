### Fixed

- Salvage of a full log whose compaction had just started answered `Full` for
  good. It now erases and reuses a segment of the unfinished snapshot for its
  mark, when the log stays refused without it.
- Salvage reusing a mark with room for one record, but needing two, now answers
  `Full` before writing either.
- A version 1 medium is reported as `VersionUnsupported(1)`, not `Unformatted`.

### Changed

- Documented: positions of an unfinished compaction may be issued again after
  any reopen with nothing written in between.
