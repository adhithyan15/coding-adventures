# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased] - F12 phase 2: the `relex:` section

### Added
- **`relex:` section** ([F12](../../../specs/F12-parser-driven-lexical-goals.md)).
  New module `relex` with `RelexRule { target, from, mode, line_number }`.
  A rule reads `TARGET from SOURCE [| SOURCE ...] in mode MODE`: where the
  parser expects `TARGET` and finds one of the `SOURCE` tokens, it re-reads
  that token in lexer mode `MODE`.
- `parse_parser_grammar_with_relex(source)` returns the grammar and, when
  the file has the section, its rules (`None` otherwise). The section is
  blanked before the rules are read, so line numbers in rule errors are
  unchanged. Refused: a second section; more than 4,096 rules
  (`MAX_RELEX_RULES`); a line over 4,096 bytes (`MAX_RELEX_LINE`); more than
  64 sources (`MAX_RELEX_FROM`); a missing `from` or `in mode`; a name that
  is not an UPPERCASE terminal or a mode identifier; stray or trailing `|`;
  a source listed twice or equal to the target; `EOF` or `LEX_ERROR` on
  either side (`RELEX_RESERVED`); and a (target, source) pair declared
  twice.
- `validate_relex_rules(rules, token_names)` and
  `cross_validate_relex(token_grammar, rules)` report undefined tokens and
  modes that are neither `default` nor a `group`.
- `compile_parser_grammar_with_relex(grammar, relex, source_file)`: with
  `None` it returns exactly what `compile_parser_grammar` returns; with
  rules it adds a `relex_rules()` function beside `parser_grammar()`.

### Changed
- `parse_parser_grammar` refuses a grammar with a `relex:` section
  (`RELEX_NEEDS_SIDE_TABLE_MESSAGE`) instead of silently dropping it: the
  rules change what the parser accepts, and `ParserGrammar` cannot carry
  them (it is built by struct literal in about 70 files, generated ones
  included, and stable Rust has no default field values). Grammars without
  the section parse exactly as before, and every committed compiled grammar
  regenerates byte-identically.

## [Unreleased] - LANG84 E6 automatic insertion (`@asi`)

### Added
- **`@asi(T, C…)`** ([F11](../../../specs/F11-grammar-token-adjacency-predicates.md)
  "Automatic insertion") replaces the "not implemented yet" rejection. It
  parses into the new `GrammarElement::AutoInsert { token, closers }`. The
  tokenizer reads the whole argument list as one token, because the comma
  is not a grammar token anywhere else.
- **Spelling and naming rules.** Arguments are UPPERCASE token names on one
  line. `T` is not one of the four implicit structural tokens: `NEWLINE`, `EOF`,
  `INDENT` or `DEDENT`. Closers are distinct and exclude `T`.
  Every malformed spelling has its own message: a missing `(`, an empty
  list, a lowercase name, a literal, a trailing or doubled comma, a missing
  `,` or `)`, a forbidden `T`, a repeated closer.
- **Validation.** `T` and the closers are token references, so the
  tokens/grammar cross-validator checks them. `@asi` is nullable, and a
  repetition whose nullable body contains it is an error, as one containing
  an adjacency predicate already is.
- **Code generation.** `compile_parser_grammar` emits
  `GrammarElement::AutoInsert { token: r#"T"#.to_string(), closers: vec![…] }`.
  The generated `use` line is unchanged, and grammars without `@asi` (all of
  them today) compile byte-identically.

## [Unreleased] - LANG84 E1 line-start guards and E8 refusal transitions

### Added
- **E1 definition guards.** A `.tokens` definition (top-level, `group`,
  `skip:` or `errors:`) may end with `@line_start` or `@input_start`, after
  any `-> ALIAS`. `TokenDefinition` gains `guard: TokenGuard` (`None`,
  `LineStart`, `InputStart`; `#[derive(Default)]`). An unknown `@…` word is a
  parse error; `@column(…)` and a `line_terminators:` directive are specified
  but rejected as "not implemented yet". An `@` inside the pattern or a
  trailing `#` comment is not a guard.
- **E8 refusal transitions (F10 amendment).** `-> refuse` is a new
  `TransitionAction::Refuse`; it must be a rule's only action. A rule head may
  end with `if COND [&& COND …]`, where `COND` is `space_before`,
  `space_after` or `line_start`, optionally negated with `!`.
  `ModeTransition` gains `conditions: Vec<TransitionCondition>`. A
  `KEYWORD="if"` value is not mistaken for a condition list.
- The code generator writes `guard: Default::default(),` and
  `conditions: vec![],` for the defaults, and fully qualified paths otherwise,
  so a generated file's `use` line never changes.

### Changed
- Every committed generated `_grammar*.rs` (and hand-written test literals)
  gained exactly those two default lines, inserted mechanically after each
  `alias:` / `in_mode:` field rather than by regeneration, so no unrelated
  source drift (#14202) came along. The CI-checked stems (Mosaic, MacroOct,
  Nib, Ruby, Python) were then regenerated and match byte for byte; Ruby's
  and Python's dedup module names (`g_<hash>`) changed because the hash covers
  the generated text.
- Security review follow-ups (fail closed, never silently drop a rule):
  - `if` in a transition head is a whitespace-delimited word, so
    `on X\tif …` splits and a bare `on X if -> …` is an error; before, the
    trigger became `X if` and the rule never fired (L1).
  - An alias containing `@` is an error: `->Y@line_start` used to become the
    alias `Y@line_start` with no guard (L3).
  - `validate_token_grammar` rejects `refuse` rules and `if` conditions in
    `mode: indentation` grammars, whose tokenizer never applies transitions
    (L2), and any transition trigger that names no token the grammar can
    emit (a definition or alias, an error definition, `KEYWORD` when there
    are keywords, or `NEWLINE`/`INDENT`/`DEDENT`/`EOF`).

## [Unreleased] - F11 token-adjacency predicates (LANG84 E6)

### Added
- `.grammar` predicates `@space_before`, `@no_space_before`,
  `@newline_before`, `@no_newline_before`, `@space_after_next` and
  `@no_space_after_next`: zero-width elements that test the gap in front of
  the next token (`code/specs/F11-grammar-token-adjacency-predicates.md`).
  LANG84 §E6's examples parse verbatim, including `!@space_after_next`.
- `GrammarElement::AdjacencyPredicate { predicate }` and the
  `AdjacencyPredicate` enum (`name`, `variant_name`, `from_name`,
  `reads_after_next`, `holds`, `Display` as `@name`).
- `compile_parser_grammar` emits predicates with the fully qualified path
  `grammar_tools::parser_grammar::AdjacencyPredicate::…`, so the generated
  `use` line is unchanged.
- Validation: a nullability analysis (`nullable_rules`, a least fixpoint over
  the rules) reports every repetition (`{ }`, `{ }+`, `{ x // sep }`) whose
  body can match without consuming a token. It is an error when the body
  involves an adjacency predicate (directly or through referenced rules) and
  a `Warning:` otherwise, because 12 existing `csharp*.grammar` files
  (`switch_block`) already have such a body. The message says what the
  parser does (stops after the first empty iteration). This replaces a first
  version that only rejected bodies where *every* path was zero-width and so
  passed `{ @space_before | NAME }` (security review).
- 17 tests: every predicate by name, the truth table, the LANG84 examples,
  predicates after tokens and under `&`/`!`/`[ ]`/`{ }+`, error messages, no
  reference side effects, validation both ways, and compiler emission.

### Changed
- `@` is now meaningful in rule bodies. Unknown names are an error that lists
  the valid ones; `@asi(...)` is rejected as "not implemented yet"; LANG84 E7
  binding forms such as `NAME@declare` are rejected as unknown predicates.
  The existing "unexpected character" test now uses `$`.

### Notes
- Grammars without predicates are byte-identical: regenerating all 94 Rust
  compiled grammars that `generate-rust-compiled-grammars` can build gives the
  same bytes before and after this change.
- The 14 non-Rust grammar-tools ports already reject `@` ("unexpected
  character"), which satisfies LANG84's must-reject rule; clearer messages and
  real ports are follow-ups recorded in F11.

## [Unreleased] - F10 declarative lexer mode transitions

### Added
- `ModeTransition` and `TransitionAction` types, plus `start_mode` and
  `transitions` fields on `TokenGrammar`, implementing the declarative
  lexer-mode transition table from `F10-declarative-lexer-modes.md`. A
  grammar can now drive context-sensitive lexing (regex-vs-division,
  template substitutions) from the `.tokens` file instead of a
  hand-written host-language callback.
- `.tokens` DSL: a `start_mode:` directive and a `transitions:` section
  whose lines read `on TOKENS [in MODE] -> ACTION [, ACTION ...]`
  (actions: `set-mode`/`push`/`pop`/`enable-skip`/`disable-skip`;
  `KEYWORD="value"` value-guard form supported).
- `parse_transition` parser, validation (undefined target/guard modes are
  rejected; `start_mode` must resolve; `MAX_TRANSITIONS` cap as a DoS
  guard), and `transitions_src`/`transition_src`/`action_src` codegen in
  `compiler.rs` (emits the table as pure data, mirroring `groups_src`).

### Changed
- All compiled `_grammar.rs` artifacts gain the two new fields as trivial
  defaults (`start_mode: None, transitions: vec![]`); behaviour is
  byte-identical to before for any grammar that declares no transitions
  (full F04 backward-compat).

### Notes
- Interpreting the table in the lexer is a separate change (F10 step 2,
  `grammar_lexer.rs`). This entry covers the grammar-tools core: types,
  parse, validation, and codegen.

## [0.6.0] - LS04 spec dump

### Added
- New `dump_spec` module exposing `dump_language_spec(token_grammar,
  parser_grammar, metadata)` — serialises a parsed grammar pair into
  the LanguageSpec v1 JSON document consumed by VS Code extension
  generation, treesitter wrappers, and other editor tooling
  (LS04).
- `infer_brackets()` helper — derives bracket pairs from conventional
  token names (`LPAREN`/`RPAREN`, `LBRACE`/`RBRACE`, etc.).
- `serde_json` dependency for the dump-spec JSON output (regular dep,
  no derive macros — keeps the dep tree small).

### Notes
- `<lang>-parser` crates can pair this with their build-time-compiled
  `ParserGrammar` and the lexer crate's `TokenGrammar` to expose a
  `<lang>-spec-dump` binary; see `code/packages/rust/twig-parser/bin/twig_spec_dump.rs`
  for the pattern.

## [0.5.0] - 2026-04-04

### Added
- `TokenGrammar.context_keywords: Vec<String>` field for context-sensitive
  keywords (words that are keywords in some syntactic positions but
  identifiers in others, like JavaScript's `async`, `await`, `get`, `set`).
- `context_keywords:` section parsing in `parse_token_grammar` — each
  indented line in the section is collected as a context keyword.
- Four new `GrammarElement` variants:
  - `PositiveLookahead { element }` — `&element` syntax; succeeds without
    consuming input if element matches.
  - `NegativeLookahead { element }` — `!element` syntax; succeeds without
    consuming input if element does NOT match.
  - `OneOrMore { element }` — `{ element }+` syntax; one-or-more repetition.
  - `SeparatedRepetition { element, separator, at_least_one }` —
    `{ element // separator }` syntax; separated repetition.
- Tokenizer: `Ampersand`, `Bang`, `Plus`, `DoubleSlash` token kinds for
  the new grammar syntax.
- Parser: `parse_element` handles `&`, `!` prefix operators, `+` suffix,
  and `//` separator inside braces.
- Compiler: `element_src` generates Rust code for all new element variants.
- `collect_token_refs` and `collect_rule_refs` updated for new variants.

## [0.4.0] - 2026-03-26

### Added
- `src/compiler.rs` — Grammar compiler module with:
  - `compile_token_grammar(grammar: &TokenGrammar, source_file: &str) → String` — generates
    Rust source with a `pub fn token_grammar() -> TokenGrammar` function.
  - `compile_parser_grammar(grammar: &ParserGrammar, source_file: &str) → String` — generates
    Rust source with a `pub fn parser_grammar() -> ParserGrammar` function.
  - All `GrammarElement` variants: `RuleReference`, `TokenReference`, `Literal`, `Sequence`,
    `Alternation`, `Repetition`, `Optional`, `Group`.
  - `rust_string_lit` uses raw strings (`r#"..."#`) to avoid backslash clutter in patterns;
    falls back to escaped strings if the value contains `"#`.
  - Groups rendered as inline `HashMap` construction block.
- `compiler` module exported from `lib.rs` as `pub mod compiler`.
- 25 inline tests in `src/compiler.rs` covering header, field content, and all element types.

## [0.3.0] - 2026-03-23

### Added

- `src/bin/grammar-tools.rs` — CLI binary exposing three subcommands:
  - `grammar-tools validate <file.tokens> <file.grammar>` — validate a pair of files
  - `grammar-tools validate-tokens <file.tokens>` — validate only the tokens file
  - `grammar-tools validate-grammar <file.grammar>` — validate only the grammar file
  - `grammar-tools --help` — print usage information
- Output format mirrors the Python `python -m grammar_tools` implementation:
  - `Validating <file> ... OK (N tokens, M skip, K error)` on success
  - `Validating <file> ... P error(s)` with indented details on failure
  - `All checks passed.` / `Found N error(s). Fix them and try again.` summary
- Exit codes: 0 = success, 1 = validation errors, 2 = usage errors
- `[[bin]]` entry added to `Cargo.toml` (`name = "grammar-tools"`)
- `tests/cli_tests.rs` — 14 integration tests invoking the binary via
  `std::process::Command`, covering all subcommands, missing files, wrong
  argument counts, unknown commands, and cross-validation warnings

## [0.2.0] - 2026-03-21

### Added

- `PatternGroup` struct for named sets of token definitions (context-sensitive lexing)
- `groups: HashMap<String, PatternGroup>` field on `TokenGrammar`
- `group NAME:` section parsing in `parse_token_grammar()` with validation:
  - Group name must match `[a-z_][a-z0-9_]*`
  - Reserved names (`default`, `skip`, `keywords`, `reserved`, `errors`) rejected
  - Duplicate group names rejected
  - Group definitions use same definition parser as other sections
- `effective_token_names()` function (returns alias names where present)
- `token_names()` now includes names from all pattern groups
- Group validation in `validate_token_grammar()`: bad regex, empty groups, naming conventions
- Comprehensive test suite for pattern groups (parsing, validation, error cases)

## [0.1.0] - 2026-03-19

### Added

- `token_grammar` module: parse `.tokens` files into `TokenGrammar` structs
  - `TokenDefinition` struct with name, pattern, is_regex, and line_number
  - `TokenGrammar` struct with definitions and keywords
  - `parse_token_grammar()` function with detailed error messages
  - `validate_token_grammar()` lint pass for duplicates, invalid regex, naming conventions
  - `token_names()` helper to extract defined token names
- `parser_grammar` module: parse `.grammar` files (EBNF) into `ParserGrammar` structs
  - `GrammarElement` enum with 8 variants: RuleReference, TokenReference, Literal, Sequence, Alternation, Repetition, Optional, Group
  - `GrammarRule` and `ParserGrammar` structs
  - Hand-written recursive descent parser (tokenizer + parser)
  - `validate_parser_grammar()` for undefined references, duplicates, unreachable rules
  - `rule_names()`, `grammar_token_references()`, `grammar_rule_references()` helpers
- `cross_validator` module: check consistency between `.tokens` and `.grammar` files
  - Reports missing token references as errors
  - Reports unused tokens as warnings
- Comprehensive test suite covering parsing, validation, error cases, and cross-validation
