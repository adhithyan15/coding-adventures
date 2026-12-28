# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Added

- **`MAX_RELEX_PAIRS = 4096`** (#22384). A `relex:` section may declare at
  most 4096 (target, from) pairs in all. The rule cap and the per-rule
  source cap alone allowed 262,144, and the parser's tables grow with the
  pairs. Over the cap: `Line N: Too many relex (target, from) pairs (max
  4096)`, the same text as the Python and Go ports.
- **F12 `relex:` section** (#21879). `.grammar` files may declare rules of
  the form `TARGET from A | B in mode MODE`. `parseParserGrammar` cuts the
  section out before the EBNF tokenizer runs (keeping line numbers) and
  returns the rules as `ParserGrammar.relex`, which is absent when the file
  has no section, so every existing grammar parses and compiles byte for
  byte as before. The parser rejects malformed lines, a second section, a
  target listed among its own sources, two rules for one (target, source)
  pair (the mode would depend on rule order), and more than
  `MAX_RELEX_RULES` (4096) rules, `MAX_RELEX_FROM` (64) sources or 4096
  characters on a line. `EOF` and `LEX_ERROR` cannot appear in a rule.
  Parsing splits on whitespace and `|` rather than
  using a backtracking regex. `validateParserGrammar` reports undefined
  tokens; `crossValidate` reports undefined tokens and modes (own groups
  only, so `toString` is not a mode). `compileParserGrammar` emits the
  rules with every string through `JSON.stringify`.
- F10 bracket-scoped regions: `parseTokenGrammar` reads the transition
  actions `open-region GROUP on paren|bracket|brace` (as
  `{ kind: "open_region", target, bracket }`) and `close-region` (as
  `{ kind: "close_region" }`). A malformed `open-region` (missing words, an
  unknown bracket kind, trailing words) is an error naming the expected
  form. `validateTokenGrammar` reports an `open-region` group that is not
  declared, and an `open_region` action without a valid bracket kind. `compileTokenGrammar` writes the `bracket` key. New exports:
  the `RegionBracket` type, `REGION_BRACKETS` and `MAX_REGION_FRAMES` (256).

### Fixed

- `compileTokenGrammar` now emits `startMode` and `transitions` (F10).
  Before this, a compiled token grammar kept its pattern groups but lost
  the rules that switch between them, so a lexer built from it never left
  its start mode: every `/` read as the start mode's guess. Each rule is
  written field by field with every string through `JSON.stringify`, in the
  same shape `parseTokenGrammar` returns (`onValue` and `inMode` present,
  `undefined` when unset). A grammar without F10 directives compiles both
  as `undefined`, as before. Existing compiled files change only when they
  are regenerated (F12 T3a, #21879).

### Changed

- Migrated test suite from `vitest` / `@vitest/coverage-v8` to `@coding-adventures/test-bootstrap` and native `node --test --experimental-transform-types` with `--experimental-test-coverage`.

## [0.2.1] - 2026-10-24

### Changed
- LANG84 E1/E8 syntax is refused with a clear "not implemented" error instead
  of being misread: a definition guard after an alias
  (`X = /x/ -> Y @line_start` used to become the alias `Y @line_start`) and an
  `if` condition list in a transition head (`on X if space_before -> pop` used
  to become the token name `X if space_before`). These features are
  implemented by the Rust grammar-tools only.
- Security review follow-up: an alias that contains `@` (a guard written
  without a space, `->Y@line_start`) is refused too, and `if` is found as a
  whitespace-delimited word, so a tab before it (`on X\tif …`) and a bare
  trailing `on X if -> …` are refused instead of read as a token name.

## [0.2.0] - 2026-06-13

### Added
- **F10 declarative lexer mode transitions** (TypeScript port of the Rust
  grammar-tools core, #5662, the merged Python port #5668, and the merged
  Ruby port #5689). A `.tokens` grammar may now declare a `start_mode:`
  directive and a `transitions:` section; the generic `GrammarLexer`
  (separate PR) interprets the table to switch lexer modes after each token,
  enabling context-sensitive lexing (JavaScript regex-vs-division, template
  substitutions) without a hand-written callback.
  - New `TransitionAction` interface (`kind` is one of
    `set_mode`/`push`/`pop`/`enable_skip`/`disable_skip`, with optional
    `target`) and `ModeTransition` interface (`onTokens`, `onValue`,
    `inMode`, `actions`, `lineNumber`).
  - `TokenGrammar` gains `readonly startMode?: string` and
    `readonly transitions?: readonly ModeTransition[]`; both default to
    `undefined` so existing grammars are unchanged.
  - Parser: `start_mode:` directive + `transitions:` section header +
    `parseTransition`/`splitInGuard` (rule form
    `on TOKENS [in MODE] -> ACTION [, ACTION ...]`, with `(A | B)`
    alternation and `KEYWORD="value"` guards).
    `transitions`/`modes`/`start_mode` added to the reserved group-name set.
  - Validator: rejects a `startMode` / `in MODE` guard / `set-mode`/`push`
    target that is not `"default"` or a declared group, and caps the rule
    count at `MAX_TRANSITIONS` (4096).
  - +17 unit tests. Fully backward compatible.

  Action-kind strings use underscores (`set_mode`/`enable_skip`) to match
  the Python and Ruby ports; the DSL keeps hyphens
  (`set-mode`/`enable-skip`).

## [0.4.0] - 2026-03-26

### Added
- `src/compiler.ts` — Grammar compiler with:
  - `compileTokenGrammar(grammar, sourceFile?) → string` — generates TypeScript source
    embedding a `TokenGrammar` as a typed object literal `export const TOKEN_GRAMMAR: TokenGrammar = {...}`.
  - `compileParserGrammar(grammar, sourceFile?) → string` — generates TypeScript source
    embedding a `ParserGrammar` as `export const PARSER_GRAMMAR: ParserGrammar = {...}`.
  - All grammar element types supported via discriminated union `type:` fields:
    `rule_reference`, `token_reference`, `literal`, `sequence`, `alternation`,
    `repetition`, `optional`, `group`.
- Both functions exported from `src/index.ts`.
- `tests/compiler.test.ts` — 31 tests covering output structure, round-trip fidelity for
  all grammar features: aliases, skip defs, groups, keywords, mode, escapeMode,
  caseInsensitive, version, special regex chars, full JSON grammar round-trip.
  Round-trip uses `new Function()` after stripping ESM imports from generated code.

## [0.3.0] - 2026-03-23

### Added

- `src/cli.ts` — CLI entry point for grammar validation. Implements three subcommands:
  - `grammar-tools validate <file.tokens> <file.grammar>` — validates both files individually and cross-validates them.
  - `grammar-tools validate-tokens <file.tokens>` — validates just a `.tokens` file.
  - `grammar-tools validate-grammar <file.grammar>` — validates just a `.grammar` file.
  - `grammar-tools --help` / `-h` / `help` — prints usage information.
- Output format matches the Python `grammar_tools` CLI: `OK (N tokens, M skip)`, `OK (P rules)`, `Cross-validating ... OK`, `All checks passed.` / `Found N error(s). Fix them and try again.`
- Exit codes: 0 = all checks passed, 1 = validation errors, 2 = usage error.
- `"bin": { "grammar-tools": "./dist/cli.js" }` added to `package.json` so the CLI binary is installed when the package is installed globally or as a local dep.
- 29 new tests in `tests/cli.test.ts` covering all subcommands, error paths, exit codes, usage output, and `main()` dispatch. Uses in-process function calls rather than subprocess spawning for speed and reliability.

## [0.2.0] - 2026-03-21

### Added

- `PatternGroup` interface for named sets of token definitions that enable context-sensitive lexing.
- `groups` optional field on `TokenGrammar` interface — a record of named pattern groups.
- `group NAME:` section parsing in `parseTokenGrammar()` with full validation:
  - Group names must be lowercase identifiers matching `[a-z_][a-z0-9_]*`.
  - Reserved names (`default`, `skip`, `keywords`, `reserved`, `errors`) are rejected.
  - Duplicate group names are rejected.
  - Group definitions use the same definition parser as other sections (regex, literal, aliases).
- `effectiveTokenNames()` function — returns token names as the parser will see them (aliases replace original names).
- `tokenNames()` now includes names from all pattern groups.
- Group validation in `validateTokenGrammar()`: bad regex detection, empty group warnings, naming convention checks.
- 20 new test cases covering pattern group parsing, validation, and error handling.

## [0.1.0] - 2026-03-19

### Added

- Initial TypeScript port of grammar-tools from Python and Go implementations.
- `parseTokenGrammar()` — parse `.tokens` files into structured `TokenGrammar` objects.
- `validateTokenGrammar()` — lint pass checking for duplicates, invalid regex, naming conventions.
- `tokenNames()` — extract the set of all defined token names.
- `parseParserGrammar()` — parse `.grammar` files (EBNF notation) into ASTs using a hand-written recursive descent parser.
- `validateParserGrammar()` — lint pass checking for undefined references, duplicates, unreachable rules.
- `ruleNames()`, `grammarTokenReferences()`, `grammarRuleReferences()` — AST query helpers.
- `crossValidate()` — check consistency between a token grammar and a parser grammar.
- TypeScript discriminated unions for grammar element types (`rule_reference`, `token_reference`, `literal`, `sequence`, `alternation`, `repetition`, `optional`, `group`).
- Full test suite ported from Python with vitest.
- Knuth-style literate programming comments preserved from the Python original.
