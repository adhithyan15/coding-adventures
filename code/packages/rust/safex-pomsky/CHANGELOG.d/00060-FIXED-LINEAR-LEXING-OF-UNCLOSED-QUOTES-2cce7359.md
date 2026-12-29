### Fixed: linear lexing of unclosed quotes

- Every unclosed `"` restarted a scan to the end of the source, so hostile
  input was lexed in quadratic time that no budget priced (#24194). An
  `UNTERMINATED` token in all three token grammars now takes the rest.
- An unterminated quote with no earlier refused construct remains a
  `SFX-POM-005` syntax error at the quote. The choice profile now reports it
  that way too, instead of `SFX-POM-003`.
- In the choice profile, `(` and `|` after an unclosed quote are no longer
  tokens, so such a source is no longer refused by the depth or arm limits
  first.
- Regression tests count tokens and lexical pieces, not time.
