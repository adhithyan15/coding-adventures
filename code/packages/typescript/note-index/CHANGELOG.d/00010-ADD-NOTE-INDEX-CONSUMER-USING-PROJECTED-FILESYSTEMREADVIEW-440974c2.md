### Add note-index consumer using projected FileSystemReadView

- Add `warrant.capabilities` requesting only `FileSystemReadView` (`readDir`, `readFile`).
- Add `buildNoteIndex` verified across 6 mandatory Hyrum-shattering schedules and 64 random seeds with zero implementation dependency.
