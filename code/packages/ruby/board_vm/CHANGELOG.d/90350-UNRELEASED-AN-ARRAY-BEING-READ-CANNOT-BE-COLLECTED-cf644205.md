## Unreleased: an Array being read cannot be collected

### Fixed

- An Array argument is read from a private copy held where the collector
  sees it: an element's `to_str` that empties the Array no longer leaves the
  rest to be collected while they are read.
- The test of a panic under an interrupt waits for the call to be in its
  wait, instead of sleeping.
