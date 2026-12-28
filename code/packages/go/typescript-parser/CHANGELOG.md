# Changelog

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
  splits, so trees are unchanged. The `parserGrammarTs58` block of
  `grammar_data.go` is regenerated. `TestTs58ShiftClosers` checks that
  `f<A<B>>(x)` is still comparisons, that lists of 200 `a < b >> c`,
  `a < (b >> c)` and their `>>>` forms keep one comparison and one shift per
  item, and that `f<a<b>>(` nested twelve times has no type arguments.
- ts5.8 parses flat lists of comparisons at any practical length (#21879 slice
  B1 follow-up). With slice B1, each `a < b` in `f(a < b, a < b, ...)` or
  `[i < 0, i < 1, ...]`, and each `<` in `a < a < a < ...`, started a type
  argument list nested inside the one before, so the rule depth grew with the
  length of the list. The grammar now checks with a lookahead,
  `call_type_arguments_ahead`, that the tokens after `<` reach a `>` followed
  by `(`, reading at most four nested `<` levels, before it tries type
  arguments in an expression. Trees are unchanged; `f<Array<number> >(x)` and
  four nested generics still parse as calls. `grammar_data.go` is regenerated.
  Before the fix, about 1,110 comparisons in one list went past the engine's
  nesting limit (10,000). `TestTs58FlatComparisonLists` checks lists of 50,
  200 and 2,000 items in arguments and arrays and a `<` chain of the same
  lengths, and `TestTs58NestedGenericCalls` checks nested generic calls.
- ts5.8 parses five more forms it used to reject (#21879 slice B1). The
  `parserGrammarTs58` block of `grammar_data.go` is regenerated from the
  fixed `ts5.8.grammar`, which now accepts type arguments on calls and `new`
  (`f<T>(x)`, `new Set<string>()`), kept only when a `(` follows, so
  `a < b > c` stays a comparison and `a < b > (c)` is a call as in tsc;
  type-literal and interface members separated by `;` or `,`, with the last
  separator optional (also the member of a mapped type, now tried before
  `object_type`); a leading `|` or `&` in unions and intersections; reserved
  words as property names (`{ default: 1 }`, `x.new`, `{ new: number }`,
  interface members); and indexed access types (`(typeof X)[number]`,
  `T["k"]`, `T[K][]`). `ts58_grammar_gaps_test.go` covers each form, and
  that `a < b > c`, `a < b && c > (d)`, an unseparated mapped type and a
  quoted `"default"` key keep their trees, and `{ a: string b: number }` and
  `x."new"` are still rejected.
- ts5.8 parses six forms it used to reject (#21879). The `parserGrammarTs58`
  block of `grammar_data.go` is regenerated from the fixed `ts5.8.grammar`:
  type operators (`keyof T`, `readonly T[]`, `infer U`) are tried before
  `type_reference`, the `extends` form of `conditional_type` comes first,
  type-only import/export specifiers (`{ type X }`, `{ type X as Y }`),
  a trailing comma after the last typed parameter, `super(...)` calls,
  and `x as const` / `x as unknown as T`. `ts58_grammar_gaps_test.go`
  covers each form, and that `{ type }` and `{ type as t }` still import a
  binding named `type`, `f(a, ...r)`, `Foo<Bar>[]` and unions still parse.
- Assignments now parse under every versioned grammar (#22207). The six
  `parserGrammarTs*` blocks of `grammar_data.go` are regenerated from
  `.grammar` files whose `assignment_expression` lists the assignment form
  first and `conditional_expression` last. The parser is an ordered-choice
  PEG, so with the conditional first `x = 5;` matched `x` and failed at `=`
  under ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8, and arrows, `as` and
  `satisfies` were unreachable in ts3.0-ts5.8. Each block was spliced from
  `grammar-tools compile-grammar -f` output (gofmt'd); splicing the output for
  the unchanged sources first reproduced the committed file byte for byte.
  `assignment_order_test.go` covers each form per version, plus a negative
  control that moves the conditional back to the front and expects
  `x = 5;` to fail.
- ts3.0, ts4.0, ts5.0 and ts5.8 templates with a substitution now parse
  (compiled `grammar_data.go` blocks regenerated; #21919). The shared rule was
  `TEMPLATE_HEAD { template_span } TEMPLATE_TAIL` with
  `template_span = expression TEMPLATE_MIDDLE`, which dropped the
  expression before the closing `TEMPLATE_TAIL`, so `` `a${b}c` `` failed.
  It is now
  `TEMPLATE_HEAD { expression TEMPLATE_MIDDLE } expression TEMPLATE_TAIL`,
  and `template_span` is gone. `TestParseTypescriptTs58TemplateLiterals` covers the four template shapes.

### Changed

- Parses token streams from the updated ts5.8 lexer (F12 T3a, #21879): `/`
  after a value is now `SLASH`, and template literals arrive as
  `TEMPLATE_HEAD`/`TEMPLATE_MIDDLE`/`TEMPLATE_TAIL`. No source change;
  listed so the package is rebuilt and retested.

## [0.3.0] - 2026-07-13

### Changed

- The parser grammar is now embedded at compile time as native Go data in
  `grammar_data.go` and consumed directly by the loader; the package no longer
  reads `code/grammars/**` at run time via `runtime.Caller`. This drops the
  filesystem capability (empty `required_capabilities.json`, `gen_capabilities.go`
  removed), lets the package build and run standalone, and fixes the previously
  dead embedded grammar (the old `_grammar.go` name is ignored by the Go
  toolchain because of its leading underscore).

## [0.2.0] - 2026-04-05

### Added
- `version string` parameter added to `ParseTypescript`, `CreateTypescriptParser`,
  and the internal `getGrammarPath` helper.
- Valid versions: `"ts1.0"`, `"ts2.0"`, `"ts3.0"`, `"ts4.0"`, `"ts5.0"`, `"ts5.8"`.
- Empty string `""` preserves the pre-0.2.0 behaviour (uses the generic
  `typescript.grammar`), keeping existing callers backward-compatible.
- Version string is forwarded to the underlying `typescript-lexer` call so
  lexer and parser grammars are always selected consistently.
- Unknown version strings return a descriptive error rather than silently
  routing to the wrong grammar.
- `required_capabilities.json` updated to declare all 7 allowed grammar file
  paths (1 generic + 6 versioned).
- `gen_capabilities.go` updated with 7 `_allowedPath_N` vars and updated
  `ReadFile` capability guard to match any of the 7 allowed paths.
- 7 new tests covering each versioned grammar and the error path for unknown
  versions.

## [0.1.1] - 2026-03-31

### Fixed

- Fixed parse failures for `let`/`const` variable declarations by relying on
  the shared fix to `typescript.grammar`. The grammar now uses `KEYWORD` instead
  of `VAR | LET | CONST`, matching what the lexer actually emits.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the Go TypeScript parser package.
- `ParseTypescript()` function that parses TypeScript source code into generic `ASTNode` trees.
- `CreateTypescriptParser()` factory function.
- Loads `typescript.grammar` from `code/grammars/`.
