# Changelog

All notable changes to the Starlark Lexer (TypeScript) package will be documented in this file.

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Removed `vitest.config.ts`; added `tests/resolve-ts.mjs` and refreshed
  `package-lock.json`. BUILD/BUILD_windows now run `npm run build` and `npm test`.

## [0.1.1] - 2026-08-17

### Fixed
- Eliminated runtime grammar loading: `tokenizeStarlark` now imports a pre-compiled `_grammar.ts` instead of `readFileSync`-ing `starlark.tokens` from `code/grammars/` on every call. The old code walked out of the installed package's own directory to a monorepo-relative path that a published npm package does not ship, so `npm install` + first use would throw `ENOENT`.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the TypeScript Starlark lexer package.
- `tokenizeStarlark()` function that tokenizes Starlark source code using the grammar-driven lexer.
- Loads `starlark.tokens` grammar file from `code/grammars/`.
- Supports Starlark keywords (`def`, `return`, `if`, `else`, `elif`, `for`, `in`, `pass`, etc.).
- Reserved keyword detection (`class`, `import`, `while`, `try`, etc.) with clear error messages.
- Indentation mode for INDENT/DEDENT/NEWLINE token emission.
- Multi-character operators (`**`, `//`, `==`, `!=`, `+=`, `-=`, `//=`, etc.).
- String literals (single, double, triple-quoted, raw, bytes).
- Comment skipping.
- Comprehensive test suite with v8 coverage.
