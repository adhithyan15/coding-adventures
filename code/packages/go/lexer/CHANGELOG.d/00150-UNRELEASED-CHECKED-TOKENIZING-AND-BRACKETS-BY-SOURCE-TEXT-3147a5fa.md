## [Unreleased] - checked tokenizing, and brackets by source text

### Added

- `(*GrammarLexer).TokenizeChecked` returns bad input as a `*LexError`.

### Fixed

- Indentation mode counts a bracket only when the source text is the bracket,
  instead of skipping tokens whose name contains `STRING`.

