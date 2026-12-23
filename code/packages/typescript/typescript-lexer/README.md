# TypeScript Lexer (TypeScript)

Tokenizes TypeScript source code using the grammar-driven lexer approach.

## What Is This?

This package is a **thin wrapper** around the generic `grammarTokenize` from the `@coding-adventures/lexer` package. It imports committed compiled grammar projections and delegates all tokenization to the generic engine. `TOKEN_GRAMMAR_TS5_8` exposes the exact TypeScript 5.8 projection for explicit downstream adapters; no source grammar is read at runtime.

## Usage

```typescript
import { tokenizeTypescript } from "@coding-adventures/typescript-lexer";

const tokens = tokenizeTypescript("let x: number = 1 + 2;");
for (const token of tokens) {
  console.log(token);
}
```

## Versions

`tokenizeTypescript(source, version)` and `createTypescriptLexer(source, version)`
take an optional version: `"ts1.0"`, `"ts2.0"`, `"ts3.0"`, `"ts4.0"`,
`"ts5.0"` or `"ts5.8"`. Omitted or `""`, the generic `typescript.tokens`
grammar is used. Any other string, including names such as `"constructor"`
that a plain JavaScript object would find on its prototype, throws
`Unknown TypeScript version "..."`.

```typescript
const tokens = tokenizeTypescript("let s = `a${b}c`;", "ts5.8");
// ... TEMPLATE_HEAD NAME TEMPLATE_TAIL ...
```

## Dependencies

- `@coding-adventures/lexer` -- provides `grammarTokenize` and `Token`
- `@coding-adventures/grammar-tools` -- parses `.tokens` files
