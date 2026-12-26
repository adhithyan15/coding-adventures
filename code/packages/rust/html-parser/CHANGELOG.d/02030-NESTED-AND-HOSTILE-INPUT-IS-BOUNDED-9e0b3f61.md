### Fixed

- Deeply nested markup no longer aborts the process with a stack overflow
  (#23705). The tree is at most 512 levels deep (`MAX_TREE_DEPTH`, as in
  Blink): deeper elements become siblings, keeping their text. The content
  tree, render tree and document summary walks no longer recurse on large
  stack frames, and accept a caller-built tree of any depth.
- Stored diagnostics are capped at 4,096 for the parser, with the rest counted
  (#23707). A page of NUL bytes went from about 524 bytes of peak heap per
  input byte to 2.

### Added

- `HtmlParserLimits`, as `HtmlParseOptions::limits`: input bytes, tree depth and
  stored diagnostics.
- `ParseError::InputTooLarge`, raised before an over-long source is parsed.
- `diagnostics_dropped` and `lexer_diagnostics_dropped` on `ParseOutput` and
  `FragmentOutput`, and `HtmlParser::diagnostics_dropped`.

### Changed

- **Breaking:** `HtmlParseOptions`, `ParseOutput`, `FragmentOutput` and
  `ParseError` have new fields or variants.
- At most the 64 innermost pending formatting elements are reconstructed.
