## [Unreleased] - nightly sweep (gallery-corpus)

### Added

- `Format::Png`.
- `structure::inspect`: size, support-matrix flag and structure keys of a JPEG,
  GIF or PNG, read from its headers (IC19 4.3).
- `archive`: bounded reading of zip files and of byte ranges cut from large
  zips. New path dependency on `zip`; CWE-409 is now discharged by test.
- Structure key `gif.empty-comment`.
