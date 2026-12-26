# Changelog

All notable changes to the JavaScript Lexer (TypeScript) package will be documented in this file.

## Unreleased

### Fixed

- Regenerated `_grammar_es2015.ts` … `_grammar_es2025.ts` in full from the
  current `code/grammars/ecmascript/es20xx.tokens`, which now carry
  `on RBRACE in template -> set-mode div` and
  `on RBRACE in template_div -> set-mode div` (#21923). The committed copies
  predated the compiler emitting `startMode`/`transitions`, so this lexer never
  switched modes; they also lagged several source fixes. Regenerating brings
  in all of it:
  - The F10 lexer modes now apply. `/` after a value lexes as SLASH, and a
    template with substitutions lexes as TEMPLATE_HEAD/MIDDLE/TAIL instead of
    failing at its closing backtick (`` `${a}` `` used to throw).
  - The token-pattern fixes already in the sources arrive: numeric-separator
    and legacy-octal number forms, templates that end at `` `$` ``, `/***/`
    as a block comment, regexes that cannot hold `\r`, and comments,
    hashbangs and whitespace that respect U+2028/U+2029.
  - The new RBRACE rules keep the modes safe on untrusted input. Regenerating
    without them would have made `` `${ `` followed by n braces quadratic here
    (8,000 braces: 443 ms; 40,000: 8 s). With them 100,000 braces lex in
    0.3–0.7 s, and the rules alone change no token of a 29-input
    valid-template corpus in any edition.
  - Still a first-slice limitation of flat modes (#21917): a substitution
    containing an operator, braces or a nested template, such as
    `` `${a + b}` ``, ends in a lexer error at its closing backtick.

### Added

- `tests/template-rbrace.test.ts`: the mode after a bare RBRACE (`/x/` must
  lex as SLASH NAME SLASH, not REGEX), a valid-template positive control, and
  `` `${ `` + 100,000 braces in every edition after a 40,000-brace probe (3 s
  and 10 s bounds).

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

## [0.2.1] - 2026-08-17

### Fixed
- Eliminated runtime grammar loading: `tokenizeJavascript`/`createJavascriptLexer` now import a pre-compiled `_grammar[_es<version>].ts` per ECMAScript edition instead of `readFileSync`-ing the `.tokens` file from `code/grammars/` on every call. The old code walked out of the installed package's own directory to a monorepo-relative path that a published npm package does not ship, so `npm install` + first use would throw `ENOENT`.

## [0.2.0] - 2026-04-05

### Added
- `tokenizeJavascript(source, version?)` — optional `version` parameter accepting
  `"es1"`, `"es3"`, `"es5"`, `"es2015"` through `"es2025"`.
  When omitted (or empty string), the generic `javascript.tokens` grammar is used
  (backwards-compatible with v0.1.x).
- `createJavascriptLexer(source, version?)` — new function returning a configured
  `GrammarLexer` instance before tokenization begins. Useful for attaching on-token
  callbacks for context-sensitive lexing.
- Versioned grammar support loads from `code/grammars/ecmascript/<version>.tokens`.
- Clear error thrown for unrecognised version strings.
- Expanded test suite covering all supported ES version strings, empty-string version,
  `createJavascriptLexer`, and error cases.

### Changed
- `tokenizeJavascript` signature is now `(source: string, version?: string): Token[]`
  — fully backwards-compatible; existing callers with one argument are unaffected.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the TypeScript JavaScript lexer package.
- `tokenizeJavascript()` function that tokenizes JavaScript source code using the grammar-driven lexer.
- Loads `javascript.tokens` grammar file from `code/grammars/`.
- Supports JavaScript keywords: `let`, `const`, `var`, `function`, `if`, `else`, `while`, `for`, `return`, `class`, `true`, `false`, `null`, `undefined`, etc.
- Supports JavaScript-specific operators: `===`, `!==`, `=>`, `==`, `!=`, `<=`, `>=`.
- Supports delimiters: `()`, `{}`, `[]`, `;`, `,`, `:`, `.`.
- Supports `$` in identifiers.
- Comprehensive test suite with v8 coverage.
