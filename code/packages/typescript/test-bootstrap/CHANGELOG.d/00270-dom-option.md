### Added

- `test-bootstrap --dom`, and `@coding-adventures/test-bootstrap/dom` for
  `node --import`: each test file's process gets `dom-env`'s DOM as its
  globals, defined once. The package under test declares `dom-env` as a `file:`
  dependency (BR05 §7).
