# Changelog


## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Added `BUILD_windows` aligned with `BUILD`.
## [0.1.0] - 2026-03-22

### Added

- Initial release of the TypeScript VHDL lexer
- Grammar-driven tokenization using `vhdl.tokens`
- Case normalization: NAME and KEYWORD values lowercased to reflect VHDL's case insensitivity
- Support for all VHDL token types (character literals, bit strings, based literals, extended identifiers, keyword operators)
- Tests covering: entity declarations, architecture blocks, case insensitivity, character literals, bit strings, operators, keywords, comments, complete design units
