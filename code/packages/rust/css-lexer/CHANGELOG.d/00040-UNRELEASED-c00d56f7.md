## Unreleased

### Security
- An unterminated comment is dropped to the end of the input, as browsers do,
  and an unquoted URL stops at an unescaped `(`. Each `/*` or `url(` without its closer used to rescan the rest of the
  sheet (#23271, CWE-1333).

### Added
- One `cwe_<id>_` test per declared weakness class, heap-bound tests, the BR10
  lint sets and `#![forbid(unsafe_code)]`.
