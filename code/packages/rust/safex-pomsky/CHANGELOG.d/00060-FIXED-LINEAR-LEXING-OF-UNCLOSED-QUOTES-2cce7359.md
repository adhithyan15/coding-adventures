### Fixed: linear lexing of unclosed quotes

- Every unclosed `"` restarted a scan to the end of the source, so hostile
  input was lexed in quadratic time that no budget priced (#24194). An
  `UNTERMINATED` token in all three token grammars now takes the rest.
- Unterminated quotes remain `SFX-POM-005` syntax errors at the quote. The
  choice profile now reports them that way too, instead of `SFX-POM-003`.
- Regression tests count tokens and lexical pieces, not time.
