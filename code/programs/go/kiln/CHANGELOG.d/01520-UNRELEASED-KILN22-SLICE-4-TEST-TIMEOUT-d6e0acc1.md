## [Unreleased] - KILN22 slice 4: test timeout

### Changed
- `BUILD` gives `go test` 30 minutes. The pilot package's own run is one of
  the tests, and lz77's KILN22 slice 4 actions take it to several minutes.
