## Unreleased

### Changed

- Exported the compiled `TOKEN_GRAMMAR` projection for explicit downstream
  adapters.

### Fixed

- Tokens now carry `startOffset`/`endOffset` (the lexer is created with
  `preserveSourceInfo: true`) so consumers can tell adjacent tokens from tokens
  separated by skipped whitespace/comments (#21009).

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80` and
  `src/_grammar.ts` excluded).

