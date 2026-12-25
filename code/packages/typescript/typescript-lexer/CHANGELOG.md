# Changelog

All notable changes to the TypeScript Lexer (TypeScript) package will be documented in this file.


## Unreleased

### Fixed

- An unknown version named after an `Object.prototype` member
  (`"constructor"`, `"__proto__"`, `"toString"`, ...) is refused with
  `Unknown TypeScript version "..."` like any other (#21928). The version
  table was a plain object, so those names found a prototype function,
  which the lexer then failed on with "grammar.definitions is not
  iterable". The table is a `Map` now.

### Changed

- The shared `ts5.8.tokens` now declares F10 lexer modes copied from ES2025
  (F12 T3a, #21879): a `/` after a value is division
  (`SLASH`/`SLASH_EQUALS` in the `div` mode), and template literals with
  substitutions lex as `TEMPLATE_HEAD`/`TEMPLATE_MIDDLE`/`TEMPLATE_TAIL`
  instead of failing. Substitutions containing operators or braces still
  need F10 regions (#21917), which replace the `template_div` mode in a
  later change. A bare `}` in the template modes (an unterminated
  template) switches to `div`, so `` `${ `` followed by n braces lexes in
  linear time instead of O(n²) (regression test included where the package
  has one). The compiled `_grammar_ts5_8.ts` is regenerated and now
  carries `startMode` and the transitions.
- Exported the compiled TypeScript 5.8 projection as `TOKEN_GRAMMAR_TS5_8`
  for explicitly selected downstream adapters.

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
## [0.2.1] - 2026-08-17

### Fixed
- Eliminated runtime grammar loading: `tokenizeTypeScript`/`createTypeScriptLexer` now import a pre-compiled `_grammar[_ts<version>].ts` per TypeScript edition instead of `readFileSync`-ing the `.tokens` file from `code/grammars/` on every call. The old code walked out of the installed package's own directory to a monorepo-relative path that a published npm package does not ship, so `npm install` + first use would throw `ENOENT`.

## [0.2.0] - 2026-04-05

### Added
- `tokenizeTypescript(source, version?)` — optional `version` parameter accepting
  `"ts1.0"`, `"ts2.0"`, `"ts3.0"`, `"ts4.0"`, `"ts5.0"`, or `"ts5.8"`.
  When omitted (or empty string), the generic `typescript.tokens` grammar is used
  (backwards-compatible with v0.1.x).
- `createTypescriptLexer(source, version?)` — new function returning a configured
  `GrammarLexer` instance before tokenization begins. Useful for attaching on-token
  callbacks for context-sensitive lexing.
- Versioned grammar support loads from `code/grammars/typescript/<version>.tokens`.
- Clear error thrown for unrecognised version strings.
- Expanded test suite covering all six TS version strings, empty-string version,
  `createTypescriptLexer`, and error cases.

### Changed
- `tokenizeTypescript` signature is now `(source: string, version?: string): Token[]`
  — fully backwards-compatible; existing callers with one argument are unaffected.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the TypeScript TypeScript lexer package.
- `tokenizeTypescript()` function that tokenizes TypeScript source code using the grammar-driven lexer.
- Loads `typescript.tokens` grammar file from `code/grammars/`.
- Supports TypeScript-specific keywords: `interface`, `type`, `enum`, `namespace`, `declare`, `readonly`, `abstract`, `implements`, `number`, `string`, `boolean`, `any`, `void`, `never`, `unknown`.
- Inherits all JavaScript keywords and operators: `let`, `const`, `var`, `function`, `===`, `!==`, `=>`, etc.
- Supports delimiters: `()`, `{}`, `[]`, `;`, `,`, `:`, `.`.
- Supports `$` in identifiers.
- Comprehensive test suite with v8 coverage.
