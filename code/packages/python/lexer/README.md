# Lexer

**Layer 6 of the computing stack** — breaks source code into tokens.

## What this package does

Implements a lexer (tokenizer/scanner) that takes raw source code as input and produces a stream of tokens. This is the first phase of any language processing pipeline: converting a flat string of characters into meaningful lexical units such as keywords, identifiers, literals, and operators.

This is a standalone text-processing package with no dependencies on other packages in the stack.

## Where it fits

```
Logic Gates → Arithmetic → CPU → ARM → Assembler → [Lexer] → Parser → Compiler → VM
```

This package is used by the **parser** package to provide the token stream that gets parsed into an abstract syntax tree.

## Future

Grammar-driven lexer generator — define token rules declaratively and generate a lexer automatically.

## Installation

```bash
uv add coding-adventures-lexer
```

## Usage

```python
from lexer import tokenize

tokens = tokenize("x = 42 + y")
# [Token(IDENTIFIER, "x"), Token(EQUALS, "="), Token(NUMBER, "42"), Token(PLUS, "+"), Token(IDENTIFIER, "y")]
```

## Resumable lexing (F12)

`GrammarLexer` can also lex **one token at a time**, so a parser can rewind
and re-read a token in another mode when its first guess was wrong (is `/`
a regex or a division?). This is the lexer half of
[F12](../../../specs/F12-parser-driven-lexical-goals.md); the parser package's
`GrammarParser.with_lexer` drives it.

```python
from grammar_tools import parse_token_grammar
from lexer import GrammarLexer

grammar = parse_token_grammar(open("es2025.tokens").read())
lx = GrammarLexer("({} / 2 / 1)", grammar)
lx.next_token(); lx.next_token(); lx.next_token()   # ( { }
mark = lx.snapshot()                  # O(1): the group stack is shared
lx.next_token()                       # REGEX "/ 2 /"  (the lexer's guess)
lx.restore(mark)
lx.next_token("div")                  # SLASH "/"      (re-read in mode div)
```

| API | What it does |
|---|---|
| `next_token(mode=None)` | Lexes exactly one token. `mode` replaces the active pattern group for this token only; the F10 transitions then run on the real group stack. Returns EOF at the end, and on every later call. |
| `snapshot()` | An immutable `LexerSnapshot` of everything the next token depends on: cursor, group stack, skip flag, last emitted token, bracket depths, and whether a `LEX_ERROR` ended the stream. O(1) in time and memory. |
| `restore(snapshot)` | Goes back to a snapshot this lexer issued. Anything else raises `ForeignSnapshotError`. |
| `offset` | The cursor, as a character index into the working source. |
| `scan_count` | The pattern scans this API has actually run (see the scan cache below). |

Rules worth knowing:

- **Deferred errors.** Text that matches no pattern becomes a token of type
  `LEX_ERROR` (`LEX_ERROR_TYPE_NAME`): one character, or a whole reserved
  word. `tokenize()` still raises `LexerError` for the same text.
- **A `LEX_ERROR` ends the stream.** Every later call returns EOF just after
  it, without scanning, until a `restore()`. The stopped flag is part of
  the snapshot. This keeps inputs like `'\'\'\…` linear.
- **Errors roll back.** If `next_token()` raises (an unknown mode,
  `UnknownLexerModeError`; a pattern that matches the empty string,
  `LexerError`), the lexer is exactly as it was before the call.
- **Standard mode only.** Indentation and layout modes, on-token callbacks
  and post-tokenize hooks raise `IncrementalLexingUnsupportedError`.
  Pre-tokenize hooks run once, on the first call. On one lexer,
  `tokenize()` and this API exclude each other
  (`TokenizeAfterIncrementalError`, `IncrementalAfterTokenizeError`).
- **Rewinding never rescans.** Which pattern matches at a position, and how
  far, is remembered by (position, pattern group); skip and error scans by
  position. A parser that rewinds and re-lexes the tokens after a re-read
  replays those scans instead of running them again, so a pattern that
  reads far and fails costs its scan once. Everything stateful (keywords,
  flags, brackets, transitions, positions) still runs per token.
  `tokenize()` never uses the cache.
- **`tokenize()` is unchanged.** Both paths run the same step function, and
  `tests/test_f12_alldiff.py` checks `tokenize()` and `next_token()`
  against a frozen copy of the pre-F12 lexer on every grammar under
  `code/grammars` (set `LEXER_F12_FULL_DIFF=1` for a longer run).

## Spec

See [06-lexer.md](../../../specs/02-lexer.md) for the full specification.
