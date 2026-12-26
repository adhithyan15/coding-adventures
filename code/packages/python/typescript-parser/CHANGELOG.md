# Changelog

All notable changes to the TypeScript Parser package will be documented in this file.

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
  splits and reads the grammar at run time, so trees are unchanged.
  `test_kept_shift_closers` checks that `f<A<B>>(x)` is still comparisons,
  that lists of 200 `a < b >> c`, `a < (b >> c)` and their `>>>` forms keep
  one comparison and one shift per item, and that `f<a<b>>(` nested twelve
  times has no type arguments.
- ts5.8 parses flat lists of comparisons at any practical length (#21879 slice
  B1 follow-up). With slice B1, each `a < b` in `f(a < b, a < b, ...)` or
  `[i < 0, i < 1, ...]`, and each `<` in `a < a < a < ...`, started a type
  argument list nested inside the one before, so the rule depth grew with the
  length of the list. The grammar now checks with a lookahead,
  `call_type_arguments_ahead`, that the tokens after `<` reach a `>` followed
  by `(`, reading at most four nested `<` levels, before it tries type
  arguments in an expression. Trees are unchanged; `f<Array<number> >(x)` and
  four nested generics still parse as calls. This package reads the grammar at
  run time. Before the fix, 32 comparisons in one list raised
  `RecursionError`. `TestTs58GrammarGaps` checks lists of 50 and 200 items in
  arguments and arrays, a `<` chain of the same lengths, and nested generic
  calls.
- ts5.8 parses five more forms it used to reject (#21879 slice B1). This
  package reads `code/grammars/typescript/ts5.8.grammar` at run time, which
  now accepts type arguments on calls and `new` (`f<T>(x)`,
  `new Set<string>()`), kept only when a `(` follows, so `a < b > c` stays a
  comparison and `a < b > (c)` is a call as in tsc; type-literal and
  interface members separated by `;` or `,`, with the last separator
  optional (also the member of a mapped type, now tried before
  `object_type`); a leading `|` or `&` in unions and intersections; reserved
  words as property names (`{ default: 1 }`, `x.new`, `{ new: number }`,
  interface members); and indexed access types (`(typeof X)[number]`,
  `T["k"]`, `T[K][]`). `TestTs58GrammarGaps` covers each form, and that
  `a < b > c`, `a < b && c > (d)`, an unseparated mapped type and a quoted
  `"default"` key keep their trees, and `{ a: string b: number }` and
  `x."new"` are still rejected.
- ts5.8 parses six forms it used to reject (#21879). This package reads
  `code/grammars/typescript/ts5.8.grammar` at run time, which now tries
  type operators (`keyof T`, `readonly T[]`, `infer U`) before
  `type_reference`, lists the `extends` form of `conditional_type` first,
  and accepts type-only import/export specifiers (`{ type X }`,
  `{ type X as Y }`), a trailing comma after the last typed parameter,
  `super(...)` calls, and `x as const` / `x as unknown as T`.
  `TestTs58GrammarGaps` covers each form, and that `{ type }` and
  `{ type as t }` still import a binding named `type`, `f(a, ...r)`,
  `Foo<Bar>[]` and unions still parse.
- Assignments now parse under every versioned grammar (#22207). This
  package reads `code/grammars/typescript/*.grammar` at run time, whose
  `assignment_expression` now lists the assignment form first and
  `conditional_expression` last. The parser is an ordered-choice PEG, so
  with the conditional first `x = 5;` matched `x` and failed at `=` under
  ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8, and arrows, `as` and `satisfies`
  were unreachable in ts3.0-ts5.8. `TestAssignmentOrder` covers each form
  per version, plus a negative control that moves the conditional back to
  the front and expects `x = 5;` to fail.
- ts3.0, ts4.0, ts5.0 and ts5.8 templates with a substitution now parse
  (#21919). The shared rule was
  `TEMPLATE_HEAD { template_span } TEMPLATE_TAIL` with
  `template_span = expression TEMPLATE_MIDDLE`, which dropped the
  expression before the closing `TEMPLATE_TAIL`, so `` `a${b}c` `` failed.
  It is now
  `TEMPLATE_HEAD { expression TEMPLATE_MIDDLE } expression TEMPLATE_TAIL`,
  and `template_span` is gone. `TestTs58TemplateLiterals` covers the four template shapes.

### Changed

- Parses token streams from the updated ts5.8 lexer (F12 T3a, #21879): `/`
  after a value is now `SLASH`, and template literals arrive as
  `TEMPLATE_HEAD`/`TEMPLATE_MIDDLE`/`TEMPLATE_TAIL`. No source change;
  listed so the package is rebuilt and retested.
- Migrated test runner from `pytest` / `pytest-cov` to `coding_adventures_test_bootstrap` TAP v14 runner.

## [0.2.0] - 2026-04-05

### Added
- `version` parameter added to `parse_typescript()` and `create_typescript_parser()`.
  Pass `"ts1.0"` through `"ts5.8"` to load the corresponding versioned grammar files
  (both `.tokens` and `.grammar`).  Omitting `version` continues to use the generic
  grammars — backward compatible.
- `_resolve_grammar_path(version)` private helper alongside the existing `_GRAMMAR_ROOT`
  and `_VALID_VERSIONS` constants, mirroring the lexer's design.
- `version` is forwarded to `tokenize_typescript()` so the lexer and parser always
  use the same versioned grammar.
- Raises `ValueError` with a clear message for unknown version strings.
- Version-specific tests covering all six supported versions plus error handling.

## [0.1.1] - 2026-03-31

### Fixed

- Updated `typescript.grammar` so that `var_declaration` and `factor` reference
  `KEYWORD` instead of `VAR | LET | CONST` and `TRUE | FALSE | NULL | UNDEFINED`.
  The grammar-driven lexer reclassifies all keyword identifiers to `KEYWORD` tokens.
  This fixes `GrammarParseError: Parse error at 1:1: Unexpected token: 'let'`.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the TypeScript parser package.
- `parse_typescript()` function that parses TypeScript source code into generic `ASTNode` trees.
- `create_typescript_parser()` factory function for creating a `GrammarParser` configured for TypeScript.
- Supports `var_declaration` (let/const/var), assignments, expression statements, and operator precedence.
- Comprehensive test suite with 80%+ coverage.
