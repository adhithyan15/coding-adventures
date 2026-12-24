# Changelog

All notable changes to the TypeScript Parser (TypeScript) package will be documented in this file.


## Unreleased

### Fixed

- ts5.8's type argument scan no longer asks for `>` where a `>>` or `>>>`
  is next (#21879 slice B1 follow-up, security review). Every `>` in
  `call_type_arguments_ahead`, `type_scan_level_1..3` and
  `type_scan_group_token` is now `type_scan_close = !RIGHT_SHIFT
  !UNSIGNED_RIGHT_SHIFT GREATER_THAN`. The Rust engine splits a `>>` in
  place when the grammar asks for `>`, and each split and each undo of one
  swept its whole memo table, so the scan made a long list of `a < b >> c`
  quadratic and nested `f<a<b>>(` exponential there. This engine never
  splits, so trees are unchanged. `_grammar_ts5_8.ts` is regenerated.
- ts5.8 parses flat lists of comparisons at any practical length (#21879 slice
  B1 follow-up). With slice B1, each `a < b` in `f(a < b, a < b, ...)` or
  `[i < 0, i < 1, ...]`, and each `<` in `a < a < a < ...`, started a type
  argument list nested inside the one before, so the rule depth grew with the
  length of the list. The grammar now checks with a lookahead,
  `call_type_arguments_ahead`, that the tokens after `<` reach a `>` followed
  by `(`, reading at most four nested `<` levels, before it tries type
  arguments in an expression. Trees are unchanged; `f<Array<number> >(x)` and
  four nested generics still parse as calls. `_grammar_ts5_8.ts` is
  regenerated. Before the fix, 50 comparisons in one list went past the
  parser's depth limit (256). `ts58-grammar-gaps.test.ts` checks lists of 50
  and 200 items in arguments and arrays, a `<` chain of the same lengths, and
  nested generic calls, also through `parseTypescript`.
- ts5.8 parses five more forms it used to reject (#21879 slice B1). The
  compiled `_grammar_ts5_8.ts` is regenerated from the fixed
  `ts5.8.grammar`, which now accepts type arguments on calls and `new`
  (`f<T>(x)`, `new Set<string>()`), kept only when a `(` follows, so
  `a < b > c` stays a comparison and `a < b > (c)` is a call as in tsc;
  type-literal and interface members separated by `;` or `,`, with the last
  separator optional (also the member of a mapped type, now tried before
  `object_type`); a leading `|` or `&` in unions and intersections; reserved
  words as property names (`{ default: 1 }`, `x.new`, `{ new: number }`,
  interface members); and indexed access types (`(typeof X)[number]`,
  `T["k"]`, `T[K][]`). `tests/ts58-grammar-gaps.test.ts` covers each form on
  the compiled `PARSER_GRAMMAR`, and that `a < b > c`, `a < b && c > (d)`,
  an unseparated mapped type and a quoted `"default"` key keep their trees,
  and `{ a: string b: number }` and `x."new"` are still rejected. The
  `parseTypescript(source, "ts5.8")` block gains six of the new forms.
  `parseTypescript(src, "ts5.8")` now parses 3 of the 17 files in
  `code/programs/typescript/build-tool/src` (0 before); the rest still stop
  at template literals (F12), the REGEX token, `>>` closing nested generics,
  or `?.` after a call.
- ts5.8 parses six forms it used to reject (#21879). The compiled
  `_grammar_ts5_8.ts` is regenerated from the fixed `ts5.8.grammar`:
  type operators (`keyof T`, `readonly T[]`, `infer U`) are tried before
  `type_reference`, the `extends` form of `conditional_type` comes first,
  type-only import/export specifiers (`{ type X }`, `{ type X as Y }`),
  a trailing comma after the last typed parameter, `super(...)` calls,
  and `x as const` / `x as unknown as T`. `tests/ts58-grammar-gaps.test.ts`
  drives the compiled ts5.8 `PARSER_GRAMMAR` directly with `GrammarParser`
  (independent of how `parseTypescript` selects a grammar) and covers each
  form, and that `{ type }` and `{ type as t }` still import a binding
  named `type`, `f(a, ...r)`, `Foo<Bar>[]` and unions still parse.
  A further block parses the same forms end to end through
  `parseTypescript(source, "ts5.8")`, which selects the compiled ts5.8
  grammar since #21928.
- `parseTypescript(source, version)` now parses with the parser grammar of
  that version (#21928). It lexed with the requested version but always
  parsed with the generic `_grammar.ts`; nothing imported the versioned
  `_grammar_ts*.ts` modules. So ts5.8 template tokens met a grammar that
  had never heard of them, and
  `` parseTypescript("let x = `a${b}c`;", "ts5.8") `` failed with
  "Expected NUMBER or STRING". The version now selects a statically
  imported compiled grammar from a `Map`, exactly as the lexer selects its
  token grammar. All six versioned modules were regenerated with
  `grammar-tools compile-grammar --force` and matched their `.grammar`
  sources byte for byte, so none changed.
- **Correction to 0.2.1.** That entry says `parseTypeScript` imports "a
  pre-compiled `_grammar[_ts<version>].ts` per TypeScript edition". Only the
  lexer did; the parser used the generic grammar for every version until
  this release. The 0.2.1 entry is left as written.
- An unknown version is refused by the parser itself, before lexing, with
  `Unknown TypeScript version "..."`, including names such as
  `"constructor"` and `"__proto__"` that a plain-object table would have
  found on `Object.prototype`.

- Assignments now parse under every versioned grammar (#22207). The
  compiled `_grammar_ts*.ts` files are regenerated from `.grammar` files
  whose `assignment_expression` lists the assignment form first and
  `conditional_expression` last. The parser is an ordered-choice PEG, so
  with the conditional first `x = 5;` matched `x` and failed at `=` under
  ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8, and arrows, `as` and `satisfies`
  were unreachable in ts3.0-ts5.8. `tests/assignment-order.test.ts` drives
  each compiled `PARSER_GRAMMAR` directly with `GrammarParser` (independent
  of how `parseTypescript` selects a grammar), plus a negative control that
  moves the conditional back to the front and expects `x = 5;` to fail.
- ts3.0, ts4.0, ts5.0 and ts5.8 templates with a substitution now parse
  (compiled `_grammar_ts*.ts` regenerated; #21919). The shared rule was
  `TEMPLATE_HEAD { template_span } TEMPLATE_TAIL` with
  `template_span = expression TEMPLATE_MIDDLE`, which dropped the
  expression before the closing `TEMPLATE_TAIL`, so `` `a${b}c` `` failed.
  It is now
  `TEMPLATE_HEAD { expression TEMPLATE_MIDDLE } expression TEMPLATE_TAIL`,
  and `template_span` is gone. Tests parse the four template shapes with the compiled ts5.8 grammar.

### Changed

- **The AST shape depends on the version.** A versioned parse returns the
  versioned grammar's tree, whose rules follow the ECMAScript
  specification (`lexical_declaration`, `variable_statement`,
  `assignment_expression`, ...), not the generic grammar's
  `var_declaration`/`expression`/`term`/`factor`. Each versioned grammar
  also knows only its release: `"ts1.0"` rejects `let`. Calls without a
  version are unchanged.
- Known gap carried in from the versioned `.grammar` sources: a bare
  assignment statement (`x = 5;`) fails in every versioned grammar except
  ts4.0, whose `assignment_expression` tries the assignment alternative
  first. The generic grammar, used when no version is given, still parses
  it.
- Tests: every version parses a representative program (declarations,
  functions, interfaces, classes, type aliases; `let`/`const` from ts2.0,
  template literals in ts5.8); the four #21919 template shapes, which drove
  `GrammarParser` with `_grammar_ts5_8.ts` by hand, now go through
  `parseTypescript`; a negative control shows the generic grammar failing
  on the ts5.8 tokens; and 100,000 nested parentheses are a
  `GrammarParseError` with `depthExceeded`, not a stack overflow, for the
  generic, ts1.0 and ts5.8 grammars.
- Parses token streams from the updated ts5.8 lexer (F12 T3a, #21879): `/`
  after a value is now `SLASH`, and template literals arrive as
  `TEMPLATE_HEAD`/`TEMPLATE_MIDDLE`/`TEMPLATE_TAIL`. No source change;
  listed so the package is rebuilt and retested.
- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).

## [0.2.1] - 2026-08-17

### Fixed
- Eliminated runtime grammar loading: `parseTypeScript`/`createTypeScriptParser` now import a pre-compiled `_grammar[_ts<version>].ts` per TypeScript edition instead of `readFileSync`-ing the `.grammar` file from `code/grammars/` on every call. The old code walked out of the installed package's own directory to a monorepo-relative path that a published npm package does not ship, so `npm install` + first use would throw `ENOENT`.
- Compiled every versioned `.grammar` file with the new `--force` flag (see csharp-parser's changelog): all 6 have pre-existing `type_annotation`/`type_predicate`-unreachable validation warnings, ts3.0+ additionally has `async_generator_expression`-unreachable, and ts5.0/ts5.8 additionally have `formal_parameter`/`formal_parameters` **undefined rule reference** errors — a dangling reference to a rule name that doesn't exist anywhere in the grammar. These are pre-existing content bugs in the grammar spec files (worth a follow-up fix), not something introduced by this change: the runtime path never validated before either, so behavior is unchanged, just no longer re-parsed from disk on every call.

## [0.2.0] - 2026-04-05

### Added
- `parseTypescript(source, version?)` — optional `version` parameter accepting
  `"ts1.0"`, `"ts2.0"`, `"ts3.0"`, `"ts4.0"`, `"ts5.0"`, or `"ts5.8"`.
  When omitted (or empty string), the generic grammars are used — backwards-compatible
  with v0.1.x.
- Versioned grammar support loads parser grammar from `code/grammars/typescript/<version>.grammar`
  and delegates to the versioned lexer grammar automatically.
- Clear error thrown for unrecognised version strings.
- Expanded test suite covering all six TS version strings, empty-string version,
  and error cases.

### Changed
- `parseTypescript` signature is now `(source: string, version?: string): ASTNode`
  — fully backwards-compatible; existing callers with one argument are unaffected.

## [0.1.0] - 2026-03-19

### Added
- Initial release of the TypeScript TypeScript parser package.
- `parseTypescript()` function that parses TypeScript source code into generic `ASTNode` trees.
- Loads `typescript.grammar` file from `code/grammars/`.
- Delegates tokenization to `@coding-adventures/typescript-lexer`.
- Supports `var_declaration` (let/const/var), assignments, expression statements, and operator precedence.
- Comprehensive test suite with v8 coverage.
