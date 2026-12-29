## Unreleased: a panic in a wrapped value's drop does not abort

### Fixed

- The free function behind `wrap_data`, which Ruby's collector calls from C,
  catches a panic in the value's `Drop` instead of aborting the process, and
  forgets the payload (#24263).
