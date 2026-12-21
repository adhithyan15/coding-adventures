# Changelog

All notable changes to `coding_adventures_javascript_lexer` will be documented in this file.

## [Unreleased]

### Changed
- Regenerated `_grammar_es2015.rb` … `_grammar_es2025.rb` after those editions' `.tokens` gained `on RBRACE in template -> set-mode div` and `on RBRACE in template_div -> set-mode div` (#21923), which stop an unterminated template from lexing in O(n²) in ports that apply lexer modes. This Ruby lexer does not apply transitions, so only line numbers change and tokenization is unchanged here.

### Fixed
- Regenerated `_grammar_es*.rb` after `LINE_COMMENT` and `HASHBANG` were updated across ECMAScript token definitions to stop before U+2028 and U+2029 (#17887).

### Fixed
- Regenerated `_grammar_es2021.rb` … `_grammar_es2025.rb` after those editions' number patterns were brought in line with ECMA-262's NumericLiteralSeparator grammar (no `1__0`, `0_17`, `1_.5`; `5.` and `5.e1` lex as one NUMBER; a legacy octal takes no fraction or exponent). LANG84 6d security review.

### Changed
- Regenerated `_grammar_es2016.rb` … `_grammar_es2025.rb` after LANG84 phase 6d added `source_ref`/`source_sha`/`PARTIAL` citation lines to the es2016–es2025 pair headers. Only line numbers change.

### Changed
- Regenerated `_grammar_es2015.rb` … `_grammar_es2024.rb` after LANG84 phase 6a added the F10 regex/division mode table (`start_mode`, `group div`, `group template_div`) to those editions' `.tokens`. The embedded grammars gain the `div` and `template_div` groups; this Ruby lexer does not apply transitions, so tokenization is unchanged here.

### Fixed
- Regenerated `_grammar_es*.rb` after the ECMAScript token patterns were fixed (#17886, #17888, #17887). A template now ends at `` `$` ``, `/***/` is a block comment, line comments and hashbangs stop at `\r`, and a regex can't hold a `\r`.

## [0.2.1] - 2026-08-17

### Fixed
- Regenerated `_grammar_es2024.rb`/`_grammar_es2025.rb`, which had drifted out of sync with the current `ecmascript/es2024.tokens`/`es2025.tokens` source (the ES2025 `REGEX` token pattern was missing the `u` unicode flag). Found by a new CI drift check that regenerates every `_grammar.rb` and fails on mismatch.

## [0.2.0] - 2026-04-05

### Added
- `version:` keyword argument on `CodingAdventures::JavascriptLexer.tokenize(source, version: nil)`
- `VALID_VERSIONS` constant listing all supported ECMAScript version strings: `"es1"`, `"es3"`, `"es5"`, `"es2015"` through `"es2025"`
- `resolve_tokens_path(version)` class method — resolves to `javascript.tokens` (generic) or `ecmascript/<version>.tokens` (versioned)
- Raises `ArgumentError` with a descriptive message when an unknown version is given
- Tests for all version-aware paths: path resolution, file existence, tokenization with version, error cases, and backward compatibility

### Changed
- `tokenize` signature changed from `tokenize(source)` to `tokenize(source, version: nil)` — fully backward compatible; existing callers require no changes

## [0.1.0] - 2026-03-19

### Added
- Initial release
- `CodingAdventures::JavascriptLexer.tokenize(source)` method that tokenizes JavaScript source code
- Loads `javascript.tokens` grammar file and delegates to `GrammarLexer`
- Supports JavaScript keywords: `let`, `const`, `var`, `function`, `if`, `else`, `while`, `for`, `return`, `class`, `true`, `false`, `null`, `undefined`
- Supports JavaScript-specific operators: `===`, `!==`, `=>`, `==`, `!=`, `<=`, `>=`
- Supports delimiters: `()`, `{}`, `[]`, `;`, `,`, `:`, `.`
- Full test suite with SimpleCov coverage >= 80%
