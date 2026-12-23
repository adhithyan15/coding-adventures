# Changelog — coding-adventures-typescript-parser

All notable changes to this package are documented here.

## [Unreleased]

### Fixed

- ts5.8's type argument scan no longer asks for `>` where a `>>` or `>>>`
  is next (#21879 slice B1 follow-up, security review). Every `>` in
  `call_type_arguments_ahead`, `type_scan_level_1..3` and
  `type_scan_group_token` is now `type_scan_close = !RIGHT_SHIFT
  !UNSIGNED_RIGHT_SHIFT GREATER_THAN`. The Rust engine splits a `>>` in
  place when the grammar asks for `>`, and each split and each undo of one
  swept its whole memo table, so the scan made a long list of `a < b >> c`
  quadratic and nested `f<a<b>>(` exponential there. This engine never
  splits, so trees are unchanged. `_grammar_ts5_8.lua` is regenerated.
- ts5.8 parses flat lists of comparisons at any practical length (#21879 slice
  B1 follow-up). With slice B1, each `a < b` in `f(a < b, a < b, ...)` or
  `[i < 0, i < 1, ...]`, and each `<` in `a < a < a < ...`, started a type
  argument list nested inside the one before, so the rule depth grew with the
  length of the list. The grammar now checks with a lookahead,
  `call_type_arguments_ahead`, that the tokens after `<` reach a `>` followed
  by `(`, reading at most four nested `<` levels, before it tries type
  arguments in an expression. Trees are unchanged; `f<Array<number> >(x)` and
  four nested generics still parse as calls. `_grammar_ts5_8.lua` is
  regenerated. Before the fix, Lua's stack overflowed between 4,000 and 5,000
  comparisons in one list. `test_ts58_grammar_gaps.lua` checks lists of 50 and
  200 items in arguments and arrays, a `<` chain of the same lengths, a
  5,000-item argument list, and nested generic calls.
- ts5.8 parses five more forms it used to reject (#21879 slice B1). The
  compiled `_grammar_ts5_8.lua` is regenerated from the fixed
  `ts5.8.grammar`, which now accepts type arguments on calls and `new`
  (`f<T>(x)`, `new Set<string>()`), kept only when a `(` follows, so
  `a < b > c` stays a comparison and `a < b > (c)` is a call as in tsc;
  type-literal and interface members separated by `;` or `,`, with the last
  separator optional (also the member of a mapped type, now tried before
  `object_type`); a leading `|` or `&` in unions and intersections; reserved
  words as property names (`{ default: 1 }`, `x.new`, `{ new: number }`,
  interface members); and indexed access types (`(typeof X)[number]`,
  `T["k"]`, `T[K][]`). `tests/test_ts58_grammar_gaps.lua` covers each form,
  and that `a < b > c`, `a < b && c > (d)`, an unseparated mapped type and a
  quoted `"default"` key keep their trees, and `{ a: string b: number }` and
  `x."new"` are still rejected.
- ts5.8 parses six forms it used to reject (#21879). The compiled
  `_grammar_ts5_8.lua` is regenerated from the fixed `ts5.8.grammar`:
  type operators (`keyof T`, `readonly T[]`, `infer U`) are tried before
  `type_reference`, the `extends` form of `conditional_type` comes first,
  type-only import/export specifiers (`{ type X }`, `{ type X as Y }`),
  a trailing comma after the last typed parameter, `super(...)` calls,
  and `x as const` / `x as unknown as T`. `tests/test_ts58_grammar_gaps.lua`
  covers each form, and that `{ type }` and `{ type as t }` still import a
  binding named `type`, `f(a, ...r)`, `Foo<Bar>[]` and unions still parse.
- Assignments now parse under every versioned grammar (#22207). The
  compiled `_grammar_ts*.lua` files are regenerated from `.grammar` files
  whose `assignment_expression` lists the assignment form first and
  `conditional_expression` last. The parser is an ordered-choice PEG, so
  with the conditional first `x = 5;` matched `x` and failed at `=` under
  ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8, and arrows, `as` and `satisfies`
  were unreachable in ts3.0-ts5.8. `tests/test_assignment_order.lua` covers
  each form per version, plus a negative control that moves the conditional
  back to the front and expects `x = 5;` to fail.
- ts3.0, ts4.0, ts5.0 and ts5.8 templates with a substitution now parse
  (compiled `_grammar_ts*.lua` regenerated; #21919). The shared rule was
  `TEMPLATE_HEAD { template_span } TEMPLATE_TAIL` with
  `template_span = expression TEMPLATE_MIDDLE`, which dropped the
  expression before the closing `TEMPLATE_TAIL`, so `` `a${b}c` `` failed.
  It is now
  `TEMPLATE_HEAD { expression TEMPLATE_MIDDLE } expression TEMPLATE_TAIL`,
  and `template_span` is gone.

### Fixed

- Eliminated runtime grammar loading. Previously, `get_grammar(version)`
  read `code/grammars/typescript/<version>.grammar` (or the unversioned
  `code/grammars/typescript/typescript.grammar`) off disk at runtime using
  a path that walked outside this package's own directory into the
  monorepo (`debug.getinfo`-based directory walk-up). That works inside a
  checkout of the monorepo, but a published LuaRocks package does not
  include `code/grammars/` — installing this rock and calling `parse`
  would raise a file-not-found error.
- Each of the 6 supported TypeScript versions' `.grammar` file, plus the
  generic/unversioned grammar, is now compiled ahead of time (via
  `grammar-tools compile-grammar`) into a `_grammar_<version>.lua` sibling
  module (`_grammar_default.lua` for the generic case) that embeds the
  parsed `ParserGrammar` as native Lua data. Since TypeScript version
  strings contain dots (e.g. `"ts1.0"`), the filenames/module names
  substitute underscores for dots (e.g. `_grammar_ts1_0.lua`) while the
  public-facing version string stays exactly `"ts1.0"`. `init.lua` now
  `require`s the appropriate precompiled module and calls its
  `parser_grammar()` constructor (cached per version) instead of reading
  and parsing a `.grammar` file from disk.
- The rockspec's `build.modules` table now lists every `_grammar_*.lua`
  submodule explicitly so `luarocks install` actually packages them.
- Public API (`parse`, `create_parser`, `get_grammar`), version
  validation, and error message text are unchanged.

## [0.2.0] — 2026-04-05

### Added

- `version` parameter added to `parse(source, version)`,
  `create_parser(source, version)`, and `get_grammar(version)`.
- Version routing: when `version` is `"ts1.0"`, `"ts2.0"`, `"ts3.0"`,
  `"ts4.0"`, `"ts5.0"`, or `"ts5.8"`, the corresponding versioned grammar
  files are loaded from `code/grammars/typescript/<version>.grammar` and the
  lexer uses `code/grammars/typescript/<version>.tokens`.
- Generic fallback: passing `nil` or `""` loads the unified grammars as
  before (backward compatible).
- Per-version parser grammar cache keyed by version string.
- Validation: unknown version strings raise a descriptive error immediately.
- Extended test suite: new `describe("version-aware parsing")` block
  covering all 6 recognized versions, `create_parser`, `get_grammar`, and
  error cases for invalid versions.

### Changed

- `M.VERSION` bumped from `"0.1.0"` to `"0.2.0"`.

## [0.1.0] — 2026-03-29

### Added

- Initial implementation of the TypeScript parser.
- Grammar-driven parsing using the `GrammarParser` engine from the `parser` package.
- Loads `code/grammars/typescript.grammar` at runtime; caches after first load.
- `parse(source)` — tokenize TypeScript and return the AST root node.
- `create_parser(source)` — build a `GrammarParser` without immediately parsing.
- `get_grammar()` — expose the loaded `ParserGrammar` for inspection.
- Comprehensive `busted` test suite covering all grammar constructs.
- Rockspec, BUILD, README, CHANGELOG, and `required_capabilities.json`.
