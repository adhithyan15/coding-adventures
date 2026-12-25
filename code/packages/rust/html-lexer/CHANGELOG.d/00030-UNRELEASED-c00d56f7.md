## Unreleased

### Changed

- **Breaking for trace readers (#23015, CWE-770):** `HtmlLexer` no longer
  traces by default. Call `.with_tracing()` on a constructed lexer to get
  `trace()` entries, which are now a bounded window of the most recent ones.

