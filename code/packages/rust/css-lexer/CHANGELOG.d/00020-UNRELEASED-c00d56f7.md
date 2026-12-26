## Unreleased

### Fixed
- Nothing panics on stylesheet input any more (CWE-248, #23118). **Removed**
  `tokenize_css`; use `try_tokenize_css`, which returns the `LexerError`.
- CSS escapes (`.md\:flex`, `\31 23`, `10px\9`), non-ASCII identifier
  characters and form feed now lex. One leading byte order mark is stripped.

### Added
- `decode_css_escapes` for identifier escapes.
- A hostile corpus and seeded "never panics" property tests.

- Input that is plain ASCII with no backslash is lexed without the escape and
  non-ASCII branches, so it costs what it did before them.

- Security (CWE-1333): the hex escape pattern first written for this change
  backtracked exponentially in Ruby and Python. It is now unambiguous, with the
  same matches. Rust was not affected.
- A backslash before a raw NUL decodes to U+FFFD.
