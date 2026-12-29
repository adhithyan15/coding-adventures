## Unreleased

### Security
- Blocks, brackets and functions nested more than 64 deep raise
  `GrammarParseError`; they used to end in `SystemStackError`.

### Added
- `test_cwe_<id>_*` tests for the declared weakness classes.
