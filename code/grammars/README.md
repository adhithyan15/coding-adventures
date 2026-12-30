# Authoring `.tokens` and `.grammar` files

Write a `.tokens` file to define how the lexer splits input into tokens. Write
a `.grammar` file to define how the parser combines those tokens into
productions. Keep the pair with the language under `code/grammars/`.

The [Grammar Tools specification](../specs/grammar-tools.md#file-formats)
is the format reference. Start here when writing or reviewing a grammar.

## A small pair

`sum.tokens`

```text
skip:
  SPACE = /[ \t]+/

NUMBER = /[0-9]+/
PLUS = "+"
```

`sum.grammar`

```text
expression = term { PLUS term } ;
term = NUMBER ;
```

For `2 + 3 + 4`, the lexer skips spaces and emits `NUMBER PLUS NUMBER PLUS NUMBER`.
The parser starts at `expression`, reads one `term`, then reads as many
`PLUS term` pairs as the input provides.

## Token definitions

| Syntax | Meaning |
| --- | --- |
| `NAME = /[a-z]+/` | Match a regular expression at the current input position. |
| `PLUS = "+"` | Match literal text. |
| `RAW_NUMBER = /[0-9]+/ -> NUMBER` | Match with one definition and emit the alias as the token type. |
| `skip:` | Patterns listed in this section consume text without emitting tokens. |
| `keywords:` | Promote listed words matched by `NAME` to `KEYWORD` tokens. |

Use uppercase token names and put section entries on indented lines.
Lines beginning with `#` are comments. In `GrammarLexer`, the first matching
active definition wins. Put longer overlapping literals first, for example
`EQEQ = "=="` before `EQ = "="`.

The format also has lexer modes, named groups, and transition rules. Check the
[format reference](../specs/grammar-tools.md#tokens-files) and the
[target lexer notes](../packages/rust/grammar-tools/README.md#line-start-guards-and-refusal-transitions-lang84-e1-e8)
before introducing one of those features.

## Parser rules

The first rule is the start rule. Use lowercase rule names and end every
production with a semicolon. Uppercase names refer to token types, including
aliases the lexer emits. Quoted literals match token text.

| Syntax | Meaning |
| --- | --- |
| `a b` | Match `a`, then `b`. |
| `a \| b` | Match an alternative. |
| `(a \| b)` | Group an expression. |
| `[a]` | Match `a` zero or one time. |
| `{a}` | Match `a` zero or more times. |

Grouping, optionals, and repetition bind before sequences, and sequences
bind before alternatives. Give every iteration of a repetition a token to
consume. For token adjacency and automatic semicolon insertion, check
[the F11 extension](../specs/F11-grammar-token-adjacency-predicates.md) and
the target parser's support.

## Check the pair

With the Python `grammar_tools` package available, parse and validate both
files, then cross-check their token references.

```python
from pathlib import Path

from grammar_tools import (
    cross_validate,
    parse_parser_grammar,
    parse_token_grammar,
    validate_parser_grammar,
    validate_token_grammar,
)

tokens = parse_token_grammar(Path("sum.tokens").read_text(encoding="utf-8"))
grammar = parse_parser_grammar(Path("sum.grammar").read_text(encoding="utf-8"))

for issue in (
    validate_token_grammar(tokens)
    + validate_parser_grammar(grammar)
    + cross_validate(tokens, grammar)
):
    print(issue)
```

Check the reported line or rule when a token or rule reference is undefined.
Run the target parser with accepted and rejected inputs after changing a
production. Changes to overlapping tokens also need a case that shows
which token wins.

## Generate TypeScript grammar modules

Once the pair validates, use the TypeScript Grammar Tools command to embed
both files in the consumer's source tree.

```bash
grammar-tools compile-tokens sum.tokens --out src/generated/sum-tokens.ts
grammar-tools compile-grammar sum.grammar --out src/generated/sum-parser.ts
```

The generated modules export `TOKEN_GRAMMAR` and `PARSER_GRAMMAR`. Pass them
to the target lexer and parser so the application can start without reading
or parsing the grammar files. Validate the pair together before generation
because each command compiles one input.

Keep the generating command in the consumer's build. Regenerate in CI and
compare the output with the committed modules. Test accepted and refused
source against the generated modules, including overlapping tokens, an
unfinished expression such as `2 +`, and token locations in reported errors.
The Warrant front end also checks source admission and profile rules.
[TypeScript Grammar Tools program](../packages/typescript/grammar-tools/README.md#program)

## Warrant

The
[Warrant pair](warrant/README.md) shows a real layout-sensitive grammar.
Its token file uses `mode: indentation` and its parser rules consume
layout tokens such as `NEWLINE`, `INDENT`, and `DEDENT`. The guarded front end
enforces Warrant's source admission, version and profile policy, and parser
budgets. The [generated front-end plan](../specs/VER04za-warrant-generated-parsers.md)
describes how those checks carry forward.

After editing the Warrant pair, follow its
[regeneration and compatibility checks](warrant/README.md). Review the
generated changes alongside the source grammar.
