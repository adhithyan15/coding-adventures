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

