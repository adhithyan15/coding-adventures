## Unreleased — arguments that are not UTF-8

### Fixed

- An argument that is not valid UTF-8 panicked the program. It is now an
  `invalid_utf8` parse error with a nonzero exit.
