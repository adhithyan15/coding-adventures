## Unreleased — arguments that are not UTF-8

### Added

- `utf8_args`: convert `std::env::args_os()` to strings, reporting an argument
  that is not valid Unicode as an `invalid_utf8` parse error.
