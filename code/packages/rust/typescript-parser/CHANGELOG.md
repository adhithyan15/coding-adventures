# Changelog

All notable changes to the `coding-adventures-typescript-parser` crate will be documented in this file.

## [Unreleased]

### Fixed

- ts5.8's type argument scan no longer asks for `>` where a `>>` or `>>>`
  is next (#21879 slice B1 follow-up, security review). Every `>` in
  `call_type_arguments_ahead`, `type_scan_level_1..3` and
  `type_scan_group_token` is now `type_scan_close = !RIGHT_SHIFT
  !UNSIGNED_RIGHT_SHIFT GREATER_THAN`. The Rust engine splits a `>>` in
  place when the grammar asks for `>`, and each split and each undo of one
  swept its whole memo table, so the scan made a long list of `a < b >> c`
  quadratic and nested `f<a<b>>(` exponential there. A 16,000-item
  list took 57 s in a release build (1.6 s without the shifts) and now takes
  1.8 s; `f<a<b>>(` nested twelve times took 70 s and now stops at the depth
  cap in 13 ms. As in the Python and Go ports and as the spec says, `>>`
  no longer closes two type argument levels in an expression, so
  `f<A<B>>(x)` now reads as comparisons rather than a call (nested generics
  that close with `>>` are slice C). In the repository's 4,429 `.ts` files,
  9 that this port parsed with slice B1 no longer parse and 2 parse to a
  different tree; each has a nested generic call or `new` closed by `>>`
  (`new Map<string, Set<string>>()`, `useState<Record<string, number>>(...)`).
  None of the 11 parses in any other port, or in this port with main's
  grammar. No other file changed. The `v_ts5_8` module of `_grammar.rs` is
  regenerated. `ts58_type_scan_never_asks_for_a_merged_closer` walks the
  compiled grammar and checks that the scan's only GREATER_THAN is the one
  behind both lookaheads; `ts58_shift_lists_stay_linear` bounds a
  4,000-item `a < b >> c` list at four times a plain `a < b` list (about ten
  times before the fix); `ts58_nested_shift_closers_finish_quickly` bounds
  twelve nested `f<a<b>>(` at 10 s (it ran for minutes in a debug build);
  `ts58_shift_closer_is_not_a_type_argument_closer` checks the trees. Each
  of the four fails with the previous grammar.
- The `MAX_RULE_DEPTH` doc gave a binding floor of 221 and a margin of about
  21%. A security review measured lower floors for a nested call after a
  comma: `f<T>(1, f<T>(1, ... x))` and `f(1, f(1, ... x))` overflow a
  default 2 MiB debug thread at a cap of 207, so the floor is 206 and the
  cap of 175 is about 15% below it. The doc now lists eleven shapes (also
  `a?.(1, ...`, `b[1, ...`, `new A<T>(1, ...`, tagged templates and plain
  calls), measured again after the grammar change above (no floor moved).
  `test_deeply_nested_input_does_not_overflow_on_default_stack` runs the
  two comma shapes too; with a cap of 210 it now aborts.
- ts5.8 parses flat lists of comparisons at any practical length (#21879 slice
  B1 follow-up). With slice B1, each `a < b` in `f(a < b, a < b, ...)` or
  `[i < 0, i < 1, ...]`, and each `<` in `a < a < a < ...`, started a type
  argument list nested inside the one before, so the rule depth grew with the
  length of the list. The grammar now checks with a lookahead,
  `call_type_arguments_ahead`, that the tokens after `<` reach a `>` followed
  by `(`, reading at most four nested `<` levels, before it tries type
  arguments in an expression. Trees are unchanged; `f<Array<number> >(x)` and
  four nested generics still parse as calls. The `v_ts5_8` module of
  `_grammar.rs` is regenerated. Before the fix, about 20 comparisons in one
  list tripped `MAX_RULE_DEPTH`; now 1,000 parse. `ts58_flat_comparison_lists`
  checks lists of 50 and 200 items in arguments and arrays and a `<` chain of
  the same lengths, and `ts58_nested_generic_calls` checks nested generic
  calls.
- `MAX_RULE_DEPTH` is lowered from 190 to 175. The native-stack floor it must
  stay under was measured with parentheses only (overflow at cap 276 then, 256
  now); nested generic calls `f<T>(f<T>(...))` overflow a default 2 MiB debug
  thread at cap 222 and indexed access inside a comparison
  `x = a < b[b[...]] > d` at 226, so 190 was only about 14% below the real
  floor (221), not the documented 31%. 175 is about 21% below it. A cap of 152
  would restore 31% but rejects two files in the repository that parse today
  (`cas-trig.test.ts` needs 171, `nib-formatter.test.ts` 167). The doc comment
  now gives the floor of each shape, and
  `test_deeply_nested_input_does_not_overflow_on_default_stack` runs the
  generic-call and indexed-access shapes as well as parentheses at 5000
  levels; with a cap of 240 it now aborts on the generic-call shape.
  Parenthesised nesting parses to 25 levels under ts5.8 (26 trips), nested
  generic calls to 30.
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
