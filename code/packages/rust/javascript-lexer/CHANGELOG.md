# Changelog

All notable changes to the `coding-adventures-javascript-lexer` crate will be documented in this file.

## 0.10.2 — Unreleased

### Fixed

- Line comments (`LINE_COMMENT`) and hashbangs (`HASHBANG`) in ECMAScript grammars
  (es1 through es2025) now stop before U+2028 (Line Separator) and U+2029
  (Paragraph Separator), matching ECMA-262 §12.3 LineTerminator definition
  (`[^\n\r\u2028\u2029]*`). Previously, `[^\n\r]*` allowed line comments and
  hashbangs to swallow following source code across U+2028/U+2029 until the next
  `\r` or `\n` (#17887).
- Regenerated `_grammar.rs` after es2015–es2025 gained `on RBRACE in template
  -> set-mode div` and `on RBRACE in template_div -> set-mode div` (#21923). A
  `}` that is neither TEMPLATE_MIDDLE nor TEMPLATE_TAIL means an unterminated
  template; leaving the template modes there stops every later `}` from
  rescanning to the end of the input. `` {`${ `` + 100,000 braces now lexes in
  about 2 s in a debug build; before, 40,000 alone took 33 s. Valid templates
  lex exactly as before (29-input corpus, all 11 editions).
- **Still quadratic here (issue #22200):** the generic lexer's
  template-depth stack forces the `template`/`template_div` group whenever a
  `}` arrives at a recorded entry depth, whatever the mode, and it keeps stale
  entries (a failed close does not pop, TEMPLATE_MIDDLE pushes without
  popping, depth saturates at 0). So `` `${ `` + n braces at depth 0,
  `` {`${} `` + n `{}` pairs, and a terminated `` `${a}${b}`; `` followed by
  n braces all still get both forward scans per brace. Only a substitution
  whose entry depth the input never returns to, such as `` {`${ `` + n braces,
  is linear here. The fix belongs in the shared lexer, not the grammar, and
  adds tests for each shape.

### Added

- `tests/template_rbrace_linear.rs`: the mode after a bare RBRACE (`/x/` must
  lex as SLASH NAME SLASH, not REGEX) in all 11 editions, a positive control
  of valid templates (nested templates, object literals and arrow bodies in
  substitutions included), and a linear-time test for `` {`${ `` + 100,000 braces.

## 0.10.1 — Unreleased — LANG84 phase 6d: pair headers cite their releases

### Fixed

- The legacy-octal-like part of es2021–es2025's `FLOAT_NUMBER` and
  `SCI_NUMBER` is now `0[0-7]*[89][0-9]*` (was `0[0-9]*[89][0-9]*`). The two
  match the same strings, but the old one was ambiguous: backtracking engines
  (the Python and TypeScript lexers that read these `.tokens`) took quadratic
  time on `0` followed by many `8`s (5 s for 20 KB). Rust's `regex` was
  already linear. Found by the 6d security re-review (L3).
- es2021–es2025 number patterns follow ECMA-262's NumericLiteralSeparator
  grammar: one `_` between two digits; none after a lone leading `0` or in a
  legacy octal / NonOctalDecimal literal; none beside `.`, an exponent or a
  radix prefix. `5.`, `5.e1` and `1.e3` lex as one NUMBER again (the fraction
  digits are optional, as in es2020), and a legacy octal no longer takes a
  fraction or exponent (`017.5`), while `08.5` does. Tables regenerated.

### Changed

- `_grammar.rs` regenerated after the es2016–es2025 `.tokens` headers
  gained `source_ref`/`source_sha`/`PARTIAL` lines (LANG84 stage G). Only
  `line_number` fields change; no pattern, group or transition differs.

## 0.10.0 — Unreleased — LANG84 phase 6a: the grammar tells a regex from a division

### Removed (breaking)

- `tokenize_javascript_division_only`. It deleted the `REGEX` and `BAD_REGEX`
  rules from the compiled grammar before lexing so that `8 / 2 / 2` could not
  become `8`, regex `/ 2 /`, `2`. LANG84 C2 forbids that kind of surgery on a
  compiled grammar, and phase 6a makes it unnecessary: every edition from
  es2015 to es2024 now carries the F10 regex/division mode table that es2025
  already had, so `tokenize_javascript_typed` lexes a `/` after a value as
  division and a `/` after an operator, opener or `return` as a regex. The
  only caller was the IIR path (`javascript-parser`'s division-only entries,
  removed in 0.65.0).

### Changed

- Regenerated `src/_grammar.rs` (`grammar-tools generate-rust-compiled-grammars
  javascript`) from the updated `es2015`–`es2025` `.tokens` files.
- `BIGINT` is a value-producing token in every moded edition, es2025
  included: `10n / 2n / 1n` is two divisions. es2025's table listed `NUMBER`
  but not `BIGINT`, so the first `/` after a bigint started a regex. That
  makes test262's `language/expressions/division/bigint-arithmetic.js` parse
  (sloppy and strict; 0 regressions over the full run).
- es1 has no `REGEX` rule, so it needs no table. es3 and es5 still have
  none; adding one also means regenerating the embedded Swift and Haskell
  `ecmascript-es{3,5}-lexer` grammars, which is left for a follow-up.

### Tests

- The division-only tests became mode-table tests over every moded edition:
  division chains after numbers, names, `)` and `]`; regexes after `=`, `(`,
  `,` and `+`; bigint division; comments and newlines between operands
  keeping positions; unterminated strings still failing.

## [Unreleased] — 2026-10-07 — CV04a exact lexical intervals

- Add `tokenize_javascript_typed_with_ranges`, delegating to the same generated
  grammar and actual generic standard matcher with bounded source-range capture.
- Preserve tokens/values/CVs/locations/ASI flags across all14 editions and actual
  template/regex/division modes; capture skipped trivia and terminal EOF.
- Expose generic owned interval types without adding dependencies or Token fields.
  This is lexical input coverage, not CV/source identity or output-byte joins.
- Record legacy bare LS/PS rejection as a grammar parity gap; do not change lexer
  acceptance through a provenance-only wrapper.

## [Unreleased]

### Fixed

- **Security review: no quadratic lexing after a huge token.** Each `-->`
  comment suppresses two tokens, and the generic lexer copied the last emitted
  token into every callback context, so a 1 MB string followed by 100,000
  comment lines allocated about 200 GB. `lexer` now lends that token instead
  (#17914). `tests/html_close_linear.rs` counts allocated bytes with a
  counting global allocator and fails if a 200 KB string before 20,000
  comment lines costs more than 64× its size (the copy cost 8 GB).
- Annex B `SingleLineHTMLCloseComment`: a `-->` that leads its line (after a
  line terminator, optional whitespace and same-line `/* */` comments, after a
  `/* */` that contains a line terminator, or at the start of the input) is now
  skipped to the end of the line, like `//`. It used to lex as `--` then `>`.
  javascript-parser's newline-led `++`/`--` split (#17840) then turned
  `[23]⏎-->[0]` into `[23]; -- > [0]` and rejected the program, which regressed
  test262 `annexB/language/comments/single-line-html-close-asi.js` (sloppy and
  strict). Before that split it passed only because the grammar misread the
  line as `[23]-- > [0]`. Every entry point gets this through one private
  `javascript_lexer` constructor: when the source contains `-->`, it adds an
  exclusive `html_close_comment` pattern group and an on-token callback that
  suppresses both halves of the comment, so no F10 mode transition fires on
  them. Sources without `-->` take the old path with no callback. It applies
  in every edition and goal; a line-leading `-->` is never valid code, so no
  previously valid program changes meaning. `<!--` is still not handled,
  because in module code it is valid code (`a<!--b`). Six tests cover the
  accepted shapes, the non-comment cases (mid-line, `-- >`, inside a template
  or block comment), regex-vs-division mode across the comment, and every
  entry point.

- **Tokens end where JavaScript ends them (#17886, #17888, #17887).** The
  ECMAScript `.tokens` patterns let a token run past its end, so comment or
  string text was lexed as code:
  - `` `$` `` didn't close a template (`\$[^{]` ate the backtick), so the
    template ran on to the next backtick;
  - `/***/` and `/* a **/` weren't block comments;
  - line comments and hashbangs swallowed code after a `\r`;
  - a regex could hold a `\r`.
  `src/_grammar.rs` is regenerated. Four unit tests cover these.
- Add explicit `tokenize_javascript_division_only` for subsets excluding regex
  literals, preserving comments, strings, token locations and version rules.
  Existing regex-capable entry points retain their behavior.

- CV02: propagate checked token-identity allocation failures as lexer errors, with an exhausted-node-budget regression.

## [0.9.0] - 2026-06-21 — newline-precedence flag (via `lexer` 0.6.0)

JS tokens now carry `TOKEN_PRECEDED_BY_NEWLINE` when a line terminator preceded
them (the underlying `lexer` crate now populates the flag). No API change here;
3 tests pin the behaviour: a token after a newline is flagged, same-line tokens
are not, and a newline *inside* a template does not flag the following token.

## [0.8.0] - 2026-06-15 — gap-044b: complex template substitutions

### Fixed
- Template literal substitutions with non-identifier expressions now lex without
  error on es2025.  Affected patterns included `${obj.name}`, `${a + b}`,
  `${f()}`, `${{a: 1}}`, `${x ? y : z}`, and multiple substitutions in one
  literal.  Root cause: F10 flat-mode transitions inside `${...}` overwrote the
  active group (to "div" / "default"), causing the closing `}` to be consumed as
  RBRACE instead of TEMPLATE_TAIL.  The fix tracks template entry depths in the
  `lexer` crate (GrammarLexer) and overrides the group at match time.
- 7 new regression tests covering the above shapes.

## [0.7.0] - 2026-06-14

### Added
- **Template-substitution lexer modes (gap-044, first slice)** — `es2025.tokens`
  now wires up template literal `${...}` substitutions via two new flat modes:
  - `template` — active immediately after `TEMPLATE_HEAD` or `TEMPLATE_MIDDLE`
    (both of which end with `${`).  It is a *flat* (set-mode) target so it
    inherits the default group's patterns (NAME, NUMBER, …) while placing its
    own `TEMPLATE_TAIL` / `TEMPLATE_MIDDLE` patterns first.  An empty body
    (`` `${}` ``) is handled by the own patterns matching the opening `}`.
  - `template_div` — active after a NAME is emitted inside `${...}` (mirrors
    the role of `div` in the outer expression: `SLASH`/`SLASH_EQUALS` override
    plus `TEMPLATE_TAIL`/`TEMPLATE_MIDDLE` at own priority so the closing `}`
    is recognised before the inherited `RBRACE`).

  New transitions added (in first-match-wins order before the general
  value-producing rule):
  ```
  on TEMPLATE_HEAD              -> set-mode template
  on TEMPLATE_MIDDLE            -> set-mode template
  on NAME in template           -> set-mode template_div
  on NAME in template_div       -> set-mode template_div
  on TEMPLATE_TAIL              -> set-mode div
  ```

  Closes closurec gap-044 for the common `${singleIdentifier}` case.
  Documented limitation: expressions containing operators (`.`, `+`, `(`, …)
  or nested `{ }` reset the mode back to `default`/`div`, losing the template
  context.  Full brace-depth support is a follow-up.

- The compiled `_grammar.rs` was regenerated from `es2025.tokens`.

## [0.6.0] - 2026-06-13

### Added
- **F10 regex-vs-division mode table (ES2025)** — `es2025.tokens` now
  declares `start_mode: default`, a flat `div` mode (`group div:` whose
  `SLASH`/`SLASH_EQUALS` patterns override `REGEX`), and a `transitions:`
  table encoding Acorn's `exprAllowed`: value-producing tokens
  (NAME/NUMBER/STRING/REGEX/`)`/`]`/`this`/`super`/`true`/`false`/`null`)
  enter `div` mode (a following `/` is DIVISION); operators, openers and
  expression-keywords (`return`/`typeof`/`in`/`new`/…) return to `default`
  (a following `/` starts a REGEX). The shared `GrammarLexer` interprets
  the table (no hand-written per-language callback). This makes `a/b/c`
  lex as three divisions and `return/re/` lex `/re/` as one REGEX token —
  closing closurec gap-092/gap-115/gap-119.
- The compiled `_grammar.rs` was regenerated from the grammars. This run
  also picks up the previously-deferred generic (`""`-version) lexer
  module that the generator emits but the committed file had been stale
  against (noted in CLOC12.99's gap-096 resolution).

## [0.5.1] - 2026-06-12

### Fixed
- **REGEX flag class (CORRECTNESS, ES2024/ES2025)** — the `REGEX` token
  pattern in `es2024.tokens` and `es2025.tokens` had the flag character
  class `[dgimsvy]`, which accidentally omitted the ES2015 `u` (unicode)
  flag — a typo introduced when `v` (unicodeSets, ES2024) was added. As
  a result a regex such as `/x/gimsuy` lexed as the truncated regex
  `/x/gims` followed by a stray identifier `uy`. Corrected the class to
  the full ES2024 set `[dgimsuvy]` (d, g, i, m, s, u, v, y) in both
  source grammars and regenerated the compiled lexer pattern. New tests
  `es2025_regex_accepts_all_modern_flags_as_one_token` and
  `es2024_regex_accepts_u_flag`. Unblocks closurec gap-096.

## [0.5.0] - 2026-05-21

### Added
- New dependency on `coding_adventures_correlation_vector` for `CVLog` and `Origin` types.
- `pub struct TokenWithCv { pub token: Token, pub cv: String }` — token paired with its CV identifier.
- `tokenize_javascript_with_cv(source, source_file, EsVersion, &mut CVLog) -> Result<Vec<TokenWithCv>, String>` — tokenize and assign a CV ID per token per CLOC03 §"Stage 1 — Lexer".
- Per-token `Origin` records: `source = source_file`, `location = "line:col"` from `Token.line` and `Token.column`. No `Contribution` appended (lexing is creation, not modification — per CLOC03).
- Module docs added a CV plumbing section linking to CLOC03.
- 4 new tests:
  - `tokenize_with_cv_assigns_an_id_per_token` — every token gets a non-empty CV.
  - `tokenize_with_cv_ids_are_unique` — uniqueness across the full token stream.
  - `tokenize_with_cv_entries_resolvable_in_log` — `cv.get(id)` returns an entry whose `Origin.source` matches the requested `source_file` and whose `location` is `"line:col"`.
  - `tokenize_with_cv_disabled_log_still_returns_tokens` — `CVLog::new(false)` keeps the API shape but skips storage (per CLOC03's production fast path).

### Notes
- The string-based and typed APIs from prior versions remain untouched; this PR is purely additive.
- The `cv` field on `TokenWithCv` is `String` because `correlation-vector` represents IDs as `String` today.
- This is the first concrete CLOC03 plumbing — the parser will consume `TokenWithCv` and inherit CV IDs onto AST nodes in a follow-up PR.

## [0.4.0] - 2026-05-21

### Added
- New dependency on `coding-adventures-javascript-tokens` for the shared `EsVersion` enum.
- `create_javascript_lexer_typed(source, EsVersion) -> GrammarLexer` — infallible typed constructor; no unknown-version error path.
- `tokenize_javascript_typed(source, EsVersion) -> Result<Vec<Token>, String>` — typed tokenizer; only error is tokenization itself.
- `pub const DEFAULT_ES_VERSION: EsVersion = EsVersion::Es2025;` — typed default. New code should prefer this over the string `DEFAULT_VERSION`.
- New tests covering the typed APIs: `tokenize_typed_es2015`, `default_es_version_constant_is_es2025`, `all_typed_versions_load`, `create_lexer_typed_returns_grammar_lexer`.

### Notes
- The existing `&str`-based APIs (`create_javascript_lexer`, `tokenize_javascript`, `DEFAULT_VERSION`) are kept for backwards compatibility. The typed APIs are the preferred surface going forward.
- This PR is part of CLOC02 Phase 1 — see CLOC01/CLOC02 in `code/specs/` for the broader rollout.

## [0.3.0] - 2026-05-20

### Removed
- Dropped support for the empty-string `""` "generic" version that pointed at the stub `code/grammars/javascript.tokens`. The stub was a 35-line proof-of-concept subset; the full ES1 through ES2025 grammars under `code/grammars/ecmascript/` supersede it.
- Removed the embedded `mod generic` block (~228 lines) from `_grammar.rs`.

### Changed
- `DEFAULT_VERSION` is now `"es2025"` (was `""`). Callers passing the old empty-string version now get `Err` with the supported-versions list.
- Crate docstring no longer mentions the "generic" grammar.

### Added
- `default_version_resolves_to_es2025` test verifies the new default.

### Migration
- Replace `tokenize_javascript(source, "")` with `tokenize_javascript(source, "es2025")` (or another explicit ES version).

### Notes
- This PR is the Rust-only first step of CLOC01 Phase 1 stub retirement. The stub `.tokens`/`.grammar` files remain on disk for now because the Go, Python, TypeScript, and Ruby ports still embed them. Those ports get equivalent follow-up PRs; once all are migrated, the stub source files will be deleted.

## [0.2.0] - 2026-04-05

### Changed
- `create_javascript_lexer(source, version)` now accepts a `version: &str` parameter and returns `Result<GrammarLexer, String>` instead of panicking.
- `tokenize_javascript(source, version)` now accepts a `version: &str` parameter and returns `Result<Vec<Token>, String>` instead of panicking.

### Added
- Version-aware grammar selection: pass `""` for the generic grammar or one of `"es1"`, `"es3"`, `"es5"`, `"es2015"`–`"es2025"` for versioned ECMAScript grammars stored in `grammars/ecmascript/`.
- `grammar_root()` helper that uses `PathBuf` navigation from `env!("CARGO_MANIFEST_DIR")` rather than string formatting.
- Returns `Err(String)` for unrecognised version strings instead of panicking on a missing file.
- New tests: `test_versioned_es2015`, `test_all_versioned_grammars`, `test_unknown_version_returns_err`, `test_create_lexer_unknown_version`.

## [0.1.0] - 2026-03-21

### Added
- `create_javascript_lexer(source)` — factory function that loads `javascript.tokens` and returns a configured `GrammarLexer`.
- `tokenize_javascript(source)` — convenience function that tokenizes JavaScript source and returns `Vec<Token>`.
- Loads grammar from `javascript.tokens` using `env!("CARGO_MANIFEST_DIR")` for reliable path resolution.
- Test suite covering variable declarations, keywords, arithmetic operators, multi-character operators, strings, numbers, comments, delimiters, whitespace, function expressions, arrow operators, and the factory function.
