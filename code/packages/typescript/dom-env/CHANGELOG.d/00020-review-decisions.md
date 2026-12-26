## 0.1.0 - 2026-12-26

### Added

- `nextSibling`, `previousSibling` and `Text.data`.
- `maxTreeBytes`: an injectable limit on the text and attribute bytes of one
  tree, on top of the per-item limits.
- A CWE-117 test: error messages never echo input.

### Changed

- Every member BR05 §4 gives to a later slice now throws
  `DomNotImplementedError`, naming the slice, on read and on write, instead of
  being silently assignable. Other expandos work as before.
