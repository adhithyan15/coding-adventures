# Changelog

## [Unreleased]

### Added (#22360 — relex pair cap)
- `MaxRelexPairs = 4096`: a `relex:` section may declare at most 4096
  (target, from) pairs in all. The rule cap and the per-rule source cap alone
  allowed 4096 × 64 = 262,144, and the parser's tables grow with the pairs. A
  rule that would pass the cap is refused with
  `Line N: Too many relex (target, from) pairs (max 4096)`
  (`RelexTooManyPairsMessage`), the same text as the Python port. Tested at
  the cap and one pair over.

### Added (F12 phase 2 — the `relex:` section, Go port)
- `.grammar` files may carry an F12 `relex:` section
  (`TARGET from A | B in mode MODE` per line; spec F12 §1, issue #21952),
  parsed exactly as the TypeScript and Rust grammar-tools do: the section
  starts at a line that is exactly `relex:`, runs over indented, blank and
  comment lines, ends at the first line in column 0, and is blanked before the
  EBNF parser runs, so every other line keeps its number.
- `RelexRule{Target, From, Mode, LineNumber}` and `ParserGrammar.Relex`:
  nil when the file has no section (so every existing grammar parses,
  compares and compiles as before), an empty non-nil slice for an empty one.
- Refusals, each `Line N: …`: a malformed line (no `from`, no `in mode
  MODE`, a bad terminal or mode name, sources not separated by `|`, a
  trailing `|`, a source listed twice, a target among its own sources,
  `EOF` or `LEX_ERROR` named), a second section, a `(target, source)` pair
  declared twice, and the caps `MaxRelexRules` (4096), `MaxRelexFrom` (64)
  and `MaxRelexLine` (4096 bytes, checked before the line is split). The line
  is split by hand and duplicates are found with a set, so a hostile line
  stays linear. The message texts are exported constants (`RelexMalformedMessage`,
  `RelexExpectedShape`, `RelexDuplicateSectionMessage`, …).
- `ValidateParserGrammar` reports a relex terminal missing from the token
  names it is given; `CrossValidate` reports, as errors, a relex terminal the
  `.tokens` file does not define and a mode that is neither `default` nor one
  of its groups. Messages match the TypeScript port's.
- `CompileParserGrammar` emits `Relex: []gt.RelexRule{…}` for a grammar with
  the section (and `[]gt.RelexRule{}` for an empty one). Output for every
  grammar without the section is unchanged byte for byte. A test compiles and
  runs the generated file to prove the literal round-trips.
- Tests: `relex_test.go` (the TypeScript `relex.test.ts` and Rust
  `relex.rs` cases, with negative controls at every cap). New code is 100%
  covered.

### Not supported
- `GenerateTwigParser` has no relex support: a Twig parser reads a token
  list, so there is nothing to re-read. The Go grammar-tools program refuses
  to generate Twig from a grammar with a `relex:` section.

### Fixed
- Sort pattern-group names in `CompileTokenGrammar` output: Go map
  iteration order is random, so generated files were never
  byte-reproducible. Tests: `TestCompileTokenGrammarGroupsSorted`.

## [0.7.1] - 2026-10-24

### Changed
- LANG84 E1/E8 syntax is refused with a clear "not implemented" error instead
  of being misread: a definition guard after an alias
  (`X = /x/ -> Y @line_start` used to become the alias `Y @line_start`) and an
  `if` condition list in a transition head (`on X if space_before -> pop` used
  to become the token name `X if space_before`). These features are
  implemented by the Rust grammar-tools only. Tests: `lang84_e1_e8_test.go`.
- Security review follow-up: an alias that contains `@` (a guard written
  without a space, `->Y@line_start`) is refused too, and `if` is found as a
  whitespace-delimited word, so a tab before it (`on X\tif …`) and a bare
  trailing `on X if -> …` are refused instead of read as a token name.

## [0.7.0] - 2026-06-14

### Added (F10 — declarative lexer mode transitions, Go port)

- **`TransitionAction`** struct — one action applied to the lexer's mode stack
  when a rule fires. `Kind` is one of `set_mode`/`push`/`pop`/`enable_skip`/
  `disable_skip` (underscores, matching the Python/Ruby/TS ports); the DSL uses
  hyphens and the parser converts. `Target` carries the group/mode name for
  `set_mode` and `push`; empty otherwise.

- **`ModeTransition`** struct — one declarative rule parsed from a
  `transitions:` line of the form `on TOKENS [in MODE] -> ACTION [, ...]`.
  Holds `OnTokens []string`, `OnValue string` (keyword-value guard),
  `InMode string` (active-mode guard), `Actions []TransitionAction`, and
  `LineNumber int`.

- **`MaxTransitions = 4096`** constant — safety cap on declared rules, matching
  all other language ports.

- **`TokenGrammar.StartMode string`** — populated by the `start_mode:` directive;
  `""` means start in the default mode (backward-compatible zero value).

- **`TokenGrammar.Transitions []ModeTransition`** — populated by the
  `transitions:` section; empty slice = no transitions (pre-F10 behaviour).

- **`splitInGuard`** (unexported) — splits `TOKENS [in MODE]` at a top-level
  ` in ` guard, ignoring any ` in ` inside a parenthesised token set.

- **`parseTransition`** (unexported) — parses one `transitions:` line into a
  `ModeTransition`, returning an error on malformed input.

- `ParseTokenGrammar` now recognises `start_mode:` and `transitions:` sections.

- `ValidateTokenGrammar` now checks that `start_mode` and all transition targets
  and guards refer to `"default"` or a declared group.

- `CompileTokenGrammar` emits `StartMode` and `Transitions` in the generated Go
  literal, enabling lossless round-trips through the compiler.

- **15 new tests** in `f10_test.go` covering: backward compatibility, `start_mode`
  parsing, transition alternation + keyword-value guards, `in` guards, all five
  action kinds, error cases (missing `->`, unknown action, missing `on`), and
  all four validation rules (undefined target mode, undefined start_mode,
  accepted declared modes, undefined in-guard mode), plus compiler round-trip.

## [0.6.0] - 2026-05-16

### Added (LANG63 — Twig codegen in grammar-tools library)
- **`twig_codegen.go`** — Two new exported functions in the `grammar_tools` package:
  - `GenerateTwigLexer(w io.Writer, tokens *TokenGrammar)` — generates `lexer.tw` from a
    `.tokens` file, producing a recursive Twig lexer with predicate functions, scan helpers,
    and a dispatch chain that matches grammar-file order.
  - `GenerateTwigCSTParser(w io.Writer, grammar *ParserGrammar)` — generates `cst-parser.tw`
    from a `.grammar` file, producing one `cst-parse-<rule>` function per grammar rule,
    with optional/repetition helpers and keyword-match helpers.
  The generated files are annotated with `; DO NOT EDIT` headers and regeneration instructions.

## [0.5.0] - 2026-04-04

### Added
- **Context keywords section**: `ContextKeywords []string` field on `TokenGrammar`,
  populated by the new `context_keywords:` section in `.tokens` files. Context
  keywords are words that are keywords in some syntactic positions but identifiers
  in others (e.g., JavaScript's `async`, `yield`, `get`, `set`).
- **Positive lookahead** (`PositiveLookahead` struct): `&element` syntax in `.grammar`
  files. Succeeds without consuming input if element matches at the current position.
- **Negative lookahead** (`NegativeLookahead` struct): `!element` syntax. Succeeds
  without consuming input if element does NOT match.
- **One-or-more repetition** (`OneOrMoreRepetition` struct): `{ element }+` syntax.
  Like zero-or-more but requires at least one match.
- **Separated repetition** (`SeparatedRepetition` struct): `{ element // separator }`
  syntax (with optional `+` suffix for one-or-more). Matches element occurrences
  separated by separator.
- Tokenizer now recognizes `&`, `!`, `+`, and `//` as grammar tokens.
- `collectRuleRefs` and `collectTokenRefs` handle all four new element types.
- Compiler (`goElementLit`) generates Go literals for all four new element types.

## [0.4.0] - 2026-03-26

### Added
- `compiler.go` — `CompileTokenGrammar(grammar *TokenGrammar, sourceFile, pkgName string) string`
  and `CompileParserGrammar(grammar *ParserGrammar, sourceFile, pkgName string) string`.
  Both functions generate Go source code that embeds the grammar as native Go data structures.
  Uses raw string literals (backtick) for most patterns; falls back to double-quoted strings
  when a pattern contains a backtick.
- 34 new tests in `compiler_test.go` covering header structure, field encoding, all grammar
  element types, and edge cases.

## [0.3.0] - Unreleased

### Added

- `ErrorDefinitions []TokenDefinition` field on `TokenGrammar` (between `SkipDefinitions` and `ReservedKeywords`).
  Populated by the new `errors:` section in `.tokens` files — patterns tried as a fallback when no normal token matches (e.g., `BAD_STRING` for unclosed strings in CSS).
- Parsing logic for the `errors:` section in `ParseTokenGrammar` (mirrors `skip:` parsing).
- Validation of `ErrorDefinitions` in `ValidateTokenGrammar` (calls `validateDefinitions(grammar.ErrorDefinitions, "error pattern")`).
- `ValidateParserGrammar(grammar *ParserGrammar, tokenNames map[string]bool) []string` — lint pass for parser grammars checking: duplicate rule names, non-lowercase rule names, undefined rule references, undefined token references (when `tokenNames` provided), and unreachable rules.
- `RuleNames() map[string]bool` method on `*ParserGrammar` — returns the set of all defined rule names.
- `RuleReferences() map[string]bool` method on `*ParserGrammar` — returns all lowercase rule names referenced in rule bodies.
- `TokenReferences() map[string]bool` method on `*ParserGrammar` — returns all UPPERCASE names referenced in rule bodies.
- `cross_validator.go` — new file with `CrossValidate(tokenGrammar *TokenGrammar, parserGrammar *ParserGrammar) []string`. Checks that every UPPERCASE name in the grammar is defined in the token grammar (error), and warns about tokens defined but never used. Synthetic tokens (NEWLINE, INDENT, DEDENT, EOF) are always valid.
- `cmd/grammar-tools/main.go` — CLI binary with three subcommands: `validate <file.tokens> <file.grammar>`, `validate-tokens <file.tokens>`, `validate-grammar <file.grammar>`. Uses `os.Args` directly (no external CLI library). Exit codes: 0 = pass, 1 = errors found, 2 = usage error.
- Comprehensive test suite for all new functionality: `ErrorDefinitions` parsing and validation (6 tests), `ValidateParserGrammar` (8 tests), `RuleNames`/`RuleReferences`/`TokenReferences` (3 tests), `CrossValidate` (4 tests).

## [0.2.0] - Unreleased

### Added
- `PatternGroup` struct for named sets of token definitions used in context-sensitive lexing.
- `Groups` field on `TokenGrammar` (`map[string]*PatternGroup`) populated by `group NAME:` sections.
- `group NAME:` section parsing with validation: lowercase identifier names, reserved name rejection (`default`, `skip`, `keywords`, `reserved`, `errors`), duplicate name rejection, and standard definition parsing within groups.
- `EffectiveTokenNames()` method on `TokenGrammar` returning alias-resolved token names (includes group definitions).
- `ValidateTokenGrammar()` function performing lint-style checks: duplicate names, invalid regexes, empty patterns, naming conventions, mode/escape validation, empty group warnings, and group definition validation.
- `TokenNames()` now includes token names from all pattern groups.
- Comprehensive test suite for pattern group parsing, validation, and error handling (13 new tests).

## [0.1.0]

### Added
- Parser resolving explicit `.tokens` structures handling language-agnostic boundary definitions parsing effectively bypassing logic overlaps iteratively safely securely translating boundaries efficiently executing natively without cross-language imports natively.
