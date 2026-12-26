## Unreleased

### Fixed
- A stylesheet or `style` attribute the CSS lexer rejects is dropped instead of
  panicking the page load (CWE-248, #23118).
- Escapes in type, class, ID and attribute selectors and in property names are
  decoded, so `.md\:flex` matches `class="md:flex"`.
- Two byte-slicing panics that non-ASCII CSS could reach: a `#é1` colour and an
  unbalanced `content` function.

### Coverage
- Every touched line and branch is covered. The crate as a whole is below the
  95% bar (83.0% line, 67.7% branch, up from 80.4% and 62.3%); closing that
  gap is not part of this fix.

- Attribute selector values are no longer trimmed of quotes, `)` or spaces
  before decoding, so `[title$="\"hi\""]` matches and `[title=" a "]` keeps
  its spaces.
