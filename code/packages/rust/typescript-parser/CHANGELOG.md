# Changelog

All notable changes to the `coding-adventures-typescript-parser` crate will be documented in this file.

## [Unreleased]

### Fixed

- ts5.8 parses five more forms it used to reject (#21879 slice B1). The
  `v_ts5_8` module of `_grammar.rs` is regenerated from the fixed
  `ts5.8.grammar` (taking only the `v_ts*` modules from
  `grammar-tools generate-rust-compiled-grammars typescript`; the other five
  are unchanged). The grammar now accepts type arguments on calls and `new`
  (`f<T>(x)`, `new Set<string>()`), kept only when a `(` follows, so
  `a < b > c` stays a comparison and `a < b > (c)` is a call as in tsc;
  type-literal and interface members separated by `;` or `,`, with the last
  separator optional (also the member of a mapped type, now tried before
  `object_type`); a leading `|` or `&` in unions and intersections; reserved
  words as property names (`{ default: 1 }`, `x.new`, `{ new: number }`,
  interface members); and indexed access types (`(typeof X)[number]`,
  `T["k"]`, `T[K][]`). `ts58_grammar_gaps_tests` cover each form, and that
  `a < b > c`, `a < b && c > (d)`, an unseparated mapped type and a quoted
  `"default"` key keep their trees, and `{ a: string b: number }` and
  `x."new"` are still rejected. Parenthesised nesting under `MAX_RULE_DEPTH`
  still parses to 28 levels under ts5.8 (29 trips).
- ts5.8 parses six forms it used to reject (#21879). The `v_ts5_8` module
  of `_grammar.rs` is regenerated from the fixed `ts5.8.grammar` (again
  taking only the `v_ts*` modules from `grammar-tools
  generate-rust-compiled-grammars typescript`; the other five are
  unchanged): type operators (`keyof T`, `readonly T[]`, `infer U`) are
  tried before `type_reference`, the `extends` form of `conditional_type`
  comes first, type-only import/export specifiers (`{ type X }`,
  `{ type X as Y }`), a trailing comma after the last typed parameter,
  `super(...)` calls, and `x as const` / `x as unknown as T`. New
  `ts58_grammar_gaps_tests` cover each form, and that `{ type }` and
  `{ type as t }` still import a binding named `type`, `f(a, ...r)`,
  `Foo<Bar>[]` and unions still parse. Parenthesised nesting under
  `MAX_RULE_DEPTH` still parses to 28 levels under ts5.8 (29 trips).
- Assignments now parse under every versioned grammar (#22207). The six
  `v_ts*` modules of `_grammar.rs` are regenerated from `.grammar` files
  whose `assignment_expression` lists the assignment form first and
  `conditional_expression` last. The parser is an ordered-choice PEG, so
  with the conditional first `x = 5;` matched `x` and failed at `=` under
  ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8, and arrows, `as` and `satisfies`
  were unreachable in ts3.0-ts5.8. Only the `v_ts*` modules are taken from
  `grammar-tools generate-rust-compiled-grammars typescript`: the generator
  also emits the `generic` module and `""` version that 0.3.0 removed.
  Regenerating the unchanged sources reproduced every `v_ts*` module byte
  for byte. New `assignment_order_tests` cover each form per version, plus
  a negative control that moves the conditional back to the front and
  expects `x = 5;` to fail.
- Parenthesised nesting under `MAX_RULE_DEPTH` now parses to 28 levels
  under ts5.8 (was 7): the assignment form's short
  `left_hand_side_expression` path parses inner groups at a shallower depth.
  The cap itself is unchanged.
- ts3.0, ts4.0, ts5.0 and ts5.8 templates with a substitution now parse
  (compiled `v_ts*` modules in `_grammar.rs` regenerated; #21919). The shared rule was
  `TEMPLATE_HEAD { template_span } TEMPLATE_TAIL` with
  `template_span = expression TEMPLATE_MIDDLE`, which dropped the
  expression before the closing `TEMPLATE_TAIL`, so `` `a${b}c` `` failed.
  It is now
  `TEMPLATE_HEAD { expression TEMPLATE_MIDDLE } expression TEMPLATE_TAIL`,
  and `template_span` is gone. New tests cover the four template shapes under ts5.8.

### Changed

- Parses token streams from the updated ts5.8 lexer (F12 T3a, #21879): `/`
  after a value is now `SLASH`, and template literals arrive as
  `TEMPLATE_HEAD`/`TEMPLATE_MIDDLE`/`TEMPLATE_TAIL`. No source change;
  listed so the package is rebuilt and retested.

## [0.3.0] - 2026-05-21

### Removed
- Dropped support for the empty-string `""` "generic" version that pointed at the stub `code/grammars/typescript.grammar`. The full TS 1.0 through 5.8 grammars under `code/grammars/typescript/` supersede it.
- Removed the embedded `mod generic` block (~103 lines) from `_grammar.rs`.

### Changed
- Crate docstring no longer mentions the "generic" grammar.

### Migration
- Replace `parse_typescript(source, "")` with `parse_typescript(source, "ts5.8")` (or another explicit TS version).

### Notes
- Rust-only second step of CLOC01 Phase 1 stub retirement (sibling of PR #3785). Other language ports (Go, Python, TypeScript, Ruby) get equivalent follow-up PRs; the stub `.grammar` source file is preserved until all ports migrate.

## [0.2.0] - 2026-04-05

### Changed
- `create_typescript_parser(source, version)` now accepts a `version: &str` parameter and returns `Result<GrammarParser, String>` instead of panicking.
- `parse_typescript(source, version)` now accepts a `version: &str` parameter and returns `Result<GrammarASTNode, String>` instead of panicking.

### Added
- Version-aware grammar selection: pass `""` for the generic grammar or one of `"ts1.0"`, `"ts2.0"`, `"ts3.0"`, `"ts4.0"`, `"ts5.0"`, `"ts5.8"` for versioned TypeScript grammars stored in `grammars/typescript/`.
- `grammar_root()` helper that uses `PathBuf` navigation from `env!("CARGO_MANIFEST_DIR")`.
- Returns `Err(String)` for unrecognised version strings instead of panicking on a missing file.
- The lexer is called with the same version string so tokens and grammar are always from the same TypeScript edition.
- New tests: `test_versioned_ts58`, `test_all_versioned_grammars`, `test_unknown_version_returns_err`, `test_create_parser_unknown_version`.

## [0.1.0] - 2026-03-21

### Added
- `create_typescript_parser(source)` — factory function that loads `typescript.grammar` and returns a configured `GrammarParser`.
- `parse_typescript(source)` — convenience function that parses TypeScript source and returns a `GrammarASTNode`.
- Loads grammar from `typescript.grammar` using `env!("CARGO_MANIFEST_DIR")` for reliable path resolution.
- Test suite covering typed declarations, expressions, function declarations, if/else, while loops, for loops, multiple statements, empty programs, interface declarations, and the factory function.
