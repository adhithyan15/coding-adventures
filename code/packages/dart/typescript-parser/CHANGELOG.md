# Changelog

All notable changes to `coding_adventures_typescript_parser` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
  splits, so trees are unchanged. `_grammar_ts5_8.dart` is regenerated and
  the conformance test pins the new grammar hash.
- ts5.8 parses flat lists of comparisons at any practical length (#21879 slice
  B1 follow-up). With slice B1, each `a < b` in `f(a < b, a < b, ...)` or
  `[i < 0, i < 1, ...]`, and each `<` in `a < a < a < ...`, started a type
  argument list nested inside the one before, so the rule depth grew with the
  length of the list. The grammar now checks with a lookahead,
  `call_type_arguments_ahead`, that the tokens after `<` reach a `>` followed
  by `(`, reading at most four nested `<` levels, before it tries type
  arguments in an expression. Trees are unchanged; `f<Array<number> >(x)` and
  four nested generics still parse as calls. `_grammar_ts5_8.dart` is
  regenerated and the conformance test pins the new grammar hash. Before the
  fix, 50 comparisons in one list failed to parse.
  `ts58_grammar_gaps_test.dart` checks lists of 50 and 200 items in arguments
  and arrays, a `<` chain of the same lengths, and nested generic calls.
- ts5.8 parses five more forms it used to reject (#21879 slice B1). The
  compiled `_grammar_ts5_8.dart` is regenerated from the fixed
  `ts5.8.grammar`, and the ts5.8 grammar hash pin in the conformance test is
  updated. The grammar now accepts type arguments on calls and `new`
  (`f<T>(x)`, `new Set<string>()`), kept only when a `(` follows, so
  `a < b > c` stays a comparison and `a < b > (c)` is a call as in tsc;
  type-literal and interface members separated by `;` or `,`, with the last
  separator optional (also the member of a mapped type, now tried before
  `object_type`); a leading `|` or `&` in unions and intersections; reserved
  words as property names (`{ default: 1 }`, `x.new`, `{ new: number }`,
  interface members); and indexed access types (`(typeof X)[number]`,
  `T["k"]`, `T[K][]`). `test/ts58_grammar_gaps_test.dart` covers each form,
  and that `a < b > c`, `a < b && c > (d)`, an unseparated mapped type and a
  quoted `"default"` key keep their trees, and `{ a: string b: number }` and
  `x."new"` are still rejected.
- ts5.8 parses six forms it used to reject (#21879). The compiled
  `_grammar_ts5_8.dart` is regenerated from the fixed `ts5.8.grammar`, and
  the ts5.8 grammar hash pin in the conformance test is updated: type
  operators (`keyof T`, `readonly T[]`, `infer U`) are tried before
  `type_reference`, the `extends` form of `conditional_type` comes first,
  type-only import/export specifiers (`{ type X }`, `{ type X as Y }`),
  a trailing comma after the last typed parameter, `super(...)` calls,
  and `x as const` / `x as unknown as T`. `test/ts58_grammar_gaps_test.dart`
  covers each form, and that `{ type }` and `{ type as t }` still import a
  binding named `type`, `f(a, ...r)`, `Foo<Bar>[]` and unions still parse.
- Assignments now parse under every versioned grammar (#22207). The
  compiled `_grammar_ts*.dart` files are regenerated from `.grammar` files
  whose `assignment_expression` lists the assignment form first and
  `conditional_expression` last, and the six grammar hash pins in the
  conformance test are updated. The parser is an ordered-choice PEG, so
  with the conditional first `x = 5;` matched `x` and failed at `=` under
  ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8, and arrows, `as` and `satisfies`
  were unreachable in ts3.0-ts5.8. `test/assignment_order_test.dart` covers
  each form per version, plus a negative control that moves the conditional
  back to the front and expects `x = 5;` to fail.
- ts3.0, ts4.0, ts5.0 and ts5.8 templates with a substitution now parse
  (compiled `_grammar_ts*.dart` regenerated, grammar hash pins updated; #21919). The shared rule was
  `TEMPLATE_HEAD { template_span } TEMPLATE_TAIL` with
  `template_span = expression TEMPLATE_MIDDLE`, which dropped the
  expression before the closing `TEMPLATE_TAIL`, so `` `a${b}c` `` failed.
  It is now
  `TEMPLATE_HEAD { expression TEMPLATE_MIDDLE } expression TEMPLATE_TAIL`,
  and `template_span` is gone.

## [0.1.0] - 2026-11-21

### Added
- Initial pure Dart implementation of TypeScript parser.
- Embedded precompiled parser grammars for 7 editions: `typescript` (generic default), `ts1.0`, `ts2.0`, `ts3.0`, `ts4.0`, `ts5.0`, and `ts5.8`.
- Standing Rule #20 compliance: 100% centralized localizable diagnostics isolated in `lib/src/messages.dart` with closed `sealed class TypescriptParserException` hierarchy.
- CWE-400 defense with 65,536 token ceiling.
- CWE-674 defense with combined 64-level nesting depth tracking parentheses, curly braces, brackets, and consecutive prefix-operator chains (`!`, `~`, `+`, `-`, `++`, `--`, `typeof`, `void`, `delete`, `await`), plus safe `StackOverflowError` backstop to typed exception.
- Bounded neutral fixture conformance replay (`typescript-baseline` AST projection and SHA-256 validation against `grammars.json`).
- 5-Class Security Resilience Showcase, 200-case PRNG property test, and 10,000-iteration mutation fuzz suite.
