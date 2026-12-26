## Unreleased

### Fixed
- A number's exponent stays with the number (`1e308`, `1e3%`, `1e3px`;
  `_grammar.rb` regenerated, #23336).
- `tokenize` raises `TypeError` for a non-String and `LexerError` for text that
  is not valid UTF-8, and strips one byte order mark.

### Security
- `tokenize` refuses more than 2 MiB or 262144 tokens.

### Added
- `rake coverage`, which adds the counts from a process for each arm of the
  compiled grammar's `GT` guard, and tests for that guard.
