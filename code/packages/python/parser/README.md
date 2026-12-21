# Parser

**Layer 7 of the computing stack** — builds abstract syntax trees from token streams.

> **Note:** The Python module name is `lang_parser` (not `parser`) to avoid conflict with Python's built-in `parser` module.

## What this package does

Builds abstract syntax trees (ASTs) from token streams using recursive descent parsing:

| Feature | Description |
|---------|-------------|
| Recursive descent | Top-down parsing strategy, one function per grammar rule |
| Operator precedence | Correctly handles precedence and associativity |
| Expression parsing | Parses arithmetic, boolean, and comparison expressions |
| Statement parsing | Parses assignments, conditionals, loops, and function definitions |
| AST construction | Produces a tree representation suitable for compilation |

## Where it fits

```
Logic Gates → Arithmetic → CPU → ARM → Assembler → Lexer → [Parser] → Compiler → VM
```

This package is used by the **bytecode-compiler** package to generate bytecode from the AST.

## Installation

```bash
uv add coding-adventures-parser
```

## Usage

```python
from lang_parser import parse

tokens = [...]  # token stream from lexer
ast = parse(tokens)
```

## LEX_ERROR tokens (F12)

The grammar lexer's one-token-at-a-time API (`GrammarLexer.next_token`, see
the lexer README and
[F12](../../../specs/F12-parser-driven-lexical-goals.md)) returns a token of
type `LEX_ERROR` for text it cannot lex, instead of raising, so a parse fails
only if it actually needs that text. `GrammarParser` never consumes one:

- a **literal** (`"enum"`) never matches a `LEX_ERROR`, even one whose text
  is exactly `enum` (a reserved word);
- a **token reference** never matches one, not even a reference spelled
  `LEX_ERROR`.

Since nothing can step over a `LEX_ERROR`, the EOF the lexer returns after
it is unreachable, so it never counts as a successful end of input: the
parse fails at the `LEX_ERROR` with the usual "Expected ..." message.
`lang_parser.grammar_parser.LEX_ERROR_TYPE_NAME` names the type.

## Spec

See [07-parser.md](../../../specs/03-parser.md) for the full specification.
