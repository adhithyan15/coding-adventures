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

## Lexing as it parses, and re-reading tokens (F12 phase 2)

`GrammarParser.with_lexer(lexer, grammar)` builds a parser that pulls tokens
from a lexer while it parses, instead of taking a finished token list. That
lets the grammar's `relex:` section (see the grammar-tools README) correct
the lexer's first guess where the meaning of the text depends on the
grammar's position. The classic case is `/`, which may start a regular
expression or be division:

```python
from grammar_tools import parse_parser_grammar, parse_token_grammar
from lexer import GrammarLexer
from lang_parser import GrammarParser

tokens = parse_token_grammar(r"""
NAME  = /[a-z]+/
REGEX = /\/[^\/\n]+\//
SLASH = /\//
skip:
  WS = /[ \t]+/
group div:
  SLASH = /\//
""")
grammar = parse_parser_grammar(
    "relex:\n  SLASH from REGEX in mode div\n"
    "expr = NAME { SLASH NAME } ;"
)
parser = GrammarParser.with_lexer(GrammarLexer("a / b / c", tokens), grammar)
ast = parser.parse()        # the guess REGEX "/ b /" is re-read as SLASH
parser.relex_stats()        # RelexStats(attempts=1, work=..., budget=...)
```

When the grammar expects `SLASH` and finds a `REGEX`, the parser asks the
lexer for that token again in mode `div` (peeking first, so a reading that
does not fit changes nothing). If it is a `SLASH`, the parse goes on and the
tokens after it are lexed again as the parser reaches them.

How it stays correct:

- **Undo on backtrack.** An element that fails undoes the re-reads made
  while it was tried, newest first; so do lookaheads, a separator with no
  element after it, and a left-recursion growth attempt that does not grow.
  Lexing is deterministic, so undoing restores the old tokens exactly.
- **Memo invalidation.** Each packrat memo entry records the furthest token
  its computation looked at. Re-reading token `p` moves the entries that
  looked at `p` or later aside (they are put back when the re-read is
  undone). Entries still being computed, the left-recursion guards and
  seeds, are never moved; a hit on a growing seed whose tokens were re-read
  since fails instead of replaying a tree that mixes two readings.
- **Two limits, failing closed.** At most `4 × (re-readable tokens seen) +
  64` re-read attempts (`RelexLimitError`), and at most `16 × rules ×
  tokens + 8 × characters + 2**20` units of work after the first attempt
  (`RelexBudgetError`). Every step is charged: element matches, memo hits,
  skipped newlines, tokens lexed and their characters, readings reused,
  overrides and memo entries moved. What is not charged costs O(1) per
  token whatever the grammar says: the relex rules become a set of `from`
  kinds and a `target -> {from: mode}` table, both hashed, with at most
  4096 (target, from) pairs.
- **Text that does not lex.** The stream ends at a `LEX_ERROR`; the parse
  fails only if it needs that text, never succeeds on the EOF a stopped
  lexer reports (`InputDoesNotLexError` is the second, independent check).

The lexer is injected: anything with `snapshot()`, `restore(state)`,
`next_token(mode=None)` and an `offset` property works (`ResumableLexer`);
`lexer.GrammarLexer` is one. It must be fresh: `with_lexer` refuses a lexer
that is not at offset 0, or that another lazy parser has already claimed
(`LexerInUseError`, a `ValueError`), and before each token it checks the
lexer is at the offset where the parser left it: a lexer moved by anything
else, before `parse()` or during it, fails the parse (`LexerFailedError`).
So a lexer left part-way can never make a parse succeed on the rest of the
input. Build a new lexer for each lazy parse and use it for nothing else. A lazy parser is single-use
(`LazyParserReusedError`), refuses pre-parse hooks, which need the whole
token list (`LazyPreParseHooksError`), and runs post-parse hooks as usual. A
lexer that raises or breaks the contract ends the parse with
`LexerFailedError`.

With no `relex:` rules a lazy parse gives exactly what
`GrammarParser(lexer.tokenize(), grammar)` gives, tree and errors alike; the
differential test checks that, and that the token-list parser itself is
unchanged, against a frozen copy of the previous parser over every grammar
in the repository.

Caveat: a lookahead's re-reads are undone with it, so `&(X)` succeeds when
the token *could* be re-read as `X`, and `!(X)` fails then. Do not use a
positive lookahead as a guard a security decision depends on.

## Spec

See [07-parser.md](../../../specs/03-parser.md) for the full specification.
