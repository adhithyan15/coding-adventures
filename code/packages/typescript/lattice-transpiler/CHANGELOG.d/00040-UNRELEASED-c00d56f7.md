## Unreleased

### Fixed

- Regression tests for selector semantics (descendant, child, sibling,
  compound, pseudo, attribute, nesting, lists, comments, pretty and minified
  output, selector-equivalence corpus). Picks up the fix in
  lattice-lexer/lattice-ast-to-css (#21009).

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

