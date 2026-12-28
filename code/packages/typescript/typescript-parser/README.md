# TypeScript Parser (TypeScript)

Parses TypeScript source code into abstract syntax trees (ASTs) using the grammar-driven parser approach.

## What Is This?

This package is a **thin wrapper** around the generic `GrammarParser` from the `@coding-adventures/parser` package. It imports the parser grammars compiled from `code/grammars/typescript/*.grammar` (committed `src/_grammar*.ts` modules; nothing is read at runtime) and delegates all parsing to the generic engine.

It sits on top of `@coding-adventures/typescript-lexer` in the stack: source text goes to the lexer, which produces tokens, and the tokens go to the grammar-driven parser, which produces a generic `ASTNode` tree.

## Usage

```typescript
import { parseTypescript } from "@coding-adventures/typescript-parser";

const ast = parseTypescript("let x = 1 + 2;");
console.log(ast.ruleName); // "program"

// A specific TypeScript release: its lexer AND its parser grammar.
const t58 = parseTypescript("let s = `a${b}c`;", "ts5.8");
```

## Versions

| `version`        | Token grammar         | Parser grammar             |
|------------------|-----------------------|----------------------------|
| `"ts1.0"`        | `ts1.0.tokens`        | `src/_grammar_ts1_0.ts`    |
| `"ts2.0"`        | `ts2.0.tokens`        | `src/_grammar_ts2_0.ts`    |
| `"ts3.0"`        | `ts3.0.tokens`        | `src/_grammar_ts3_0.ts`    |
| `"ts4.0"`        | `ts4.0.tokens`        | `src/_grammar_ts4_0.ts`    |
| `"ts5.0"`        | `ts5.0.tokens`        | `src/_grammar_ts5_0.ts`    |
| `"ts5.8"`        | `ts5.8.tokens`        | `src/_grammar_ts5_8.ts`    |
| omitted or `""`  | `typescript.tokens`   | `src/_grammar.ts`          |

- The version selects both halves, so the parser always knows the token
  types its lexer produces (only ts5.8 lexes template substitutions into
  `TEMPLATE_HEAD`/`TEMPLATE_MIDDLE`/`TEMPLATE_TAIL`).
- The tree shape follows the version. The generic grammar is a small
  teaching grammar (`var_declaration`, `expression`, `term`, `factor`); the
  versioned grammars use the ECMAScript specification's rule names
  (`lexical_declaration`, `variable_statement`, `assignment_expression`,
  ...) and know only their release's syntax: `"ts1.0"` has no `let`.
- Any other version string throws `Unknown TypeScript version "..."`
  before anything is lexed.
- Deeply nested input is refused with a `GrammarParseError` whose
  `depthExceeded` is true, not a stack overflow (see the
  `@coding-adventures/parser` README, "Nesting limit").

Known gaps in the versioned grammars (in the `.grammar` sources, not this
wrapper): a bare assignment statement such as `x = 5;` fails in every
versioned grammar except ts4.0, because `assignment_expression` tries
`conditional_expression` before the assignment alternative and the parser
commits to the first match. The ts5.8 lexer cannot yet end a substitution
after a number, a `)` or a nested template (`` `${1}` ``, `` `${f(b)}` ``),
the documented first-slice limit of its template modes.

## Dependencies

- `@coding-adventures/typescript-lexer` -- tokenizes TypeScript source code
- `@coding-adventures/parser` -- provides `GrammarParser` and `ASTNode`
- `@coding-adventures/grammar-tools` -- parses `.grammar` files
