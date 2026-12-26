## Unreleased

### Fixed
- The last declaration of a block may omit its `;`, and `;;` is an empty
  declaration (`_grammar.rb` regenerated from `css.grammar`, #23091).

### Added
- `rake coverage`, which adds the counts from a process for each arm of the
  compiled grammar's `GT` guard, and tests for that guard.
