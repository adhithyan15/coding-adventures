## [Unreleased] - checked tokenizing, and brackets by source text

### Added

- `(*GrammarLexer).TokenizeChecked` returns bad input as a `*LexError`.

### Fixed

- Indentation mode counts a bracket only when the source text is the bracket,
  instead of skipping tokens whose name contains `STRING`.

- The spaces after a closing bracket on a continued line are skipped, so that a
  grammar with no whitespace skip (several Python grammars) still lexes them
  once the line is no longer mistaken for a new one.

