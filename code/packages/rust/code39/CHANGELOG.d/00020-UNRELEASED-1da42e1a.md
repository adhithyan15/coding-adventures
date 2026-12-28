## [Unreleased]

### Changed

- Human-readable text now has a Linux backend (`text-native-cairo`), so the
  glyph-run test runs on Linux and the "missing platform text backend" test is
  limited to hosts with no text backend, matching `barcode-layout-1d`.

