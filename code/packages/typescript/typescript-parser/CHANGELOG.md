# Changelog

All notable changes to the TypeScript Parser (TypeScript) package will be documented in this file.


## Unreleased

### Fixed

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
