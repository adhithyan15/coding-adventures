## Unreleased

### Security
- A thrown parse error names a position and no longer quotes the source.

### Added
- One `cwe_<id>_` test per declared weakness class, the BR10 lint sets and
  `#![forbid(unsafe_code)]`.
