## Unreleased: foreground test loops

### Fixed

- The foreground test used a straight-line program, which finishes in one
  background slice since a slice became one lap (BVM22); it now loops.
