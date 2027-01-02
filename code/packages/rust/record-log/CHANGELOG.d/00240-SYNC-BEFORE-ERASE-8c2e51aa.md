### Fixed

- `open` erased old segments before syncing the segment that made them old. A
  process crash before `compact`'s last sync, then a power cut after that erase,
  lost committed records. Every kept segment is now synced before any erase.

### Added

- `FaultyMedium::restart`: a process crash, after which unsynced bytes are
  still visible but can still be lost to a power cut.
