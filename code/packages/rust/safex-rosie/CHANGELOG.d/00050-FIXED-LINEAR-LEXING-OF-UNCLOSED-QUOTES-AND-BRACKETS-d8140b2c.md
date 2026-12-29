### Fixed: linear lexing of unclosed quotes and brackets

- Every unclosed `"` restarted a scan to the end of the source, and every
  unclosed `[` one to the end of its line, so hostile input was lexed in
  quadratic time that no budget priced (#24194). `UNTERMINATED` and
  `UNTERMINATED_CLASS` tokens now take that text.
- Diagnostic codes and categories at the delimiter are unchanged. Braces or
  slashes after an unclosed delimiter are no longer tokens, so such a source is
  no longer refused by the nesting or arm limits first.
- Regression tests count tokens and lexical pieces, not time.
