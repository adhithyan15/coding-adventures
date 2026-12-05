# Changelog

## Unreleased

- Migrate test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and `node --test --experimental-test-coverage`.
- Add conditional `exports` (`development`, `module`, `types`, `import`) while preserving `"main": "src/index.ts"`.
- Run the shared symbolic-ir dependency lock through Bash explicitly on Windows.

- Added `MatchDeclareContext` for predicate-aware pattern declaration
  compilation.
- Added `RuleStore` for named compiled rewrite rules.

## 0.1.0

- Initial TypeScript port of structural pattern matching, rule application,
  and fixed-point rewriting.
