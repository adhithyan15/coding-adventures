# Lexer

A Rust crate providing two lexer implementations: a hand-written Python tokenizer and a grammar-driven universal lexer.

## What is a lexer?

A lexer (also called a tokenizer or scanner) is the first stage of every compiler and interpreter. It takes raw source code as a string and breaks it into a sequence of **tokens** — the smallest meaningful units of the language, like numbers, names, operators, and keywords.

## Two approaches

### 1. Hand-written lexer (`tokenizer` module)

A character-by-character lexer with rules baked into Rust code. It reads one character at a time and uses match/if logic to decide what token to produce. This is the approach used by most production compilers.

```rust
use lexer::tokenizer::{Lexer, LexerConfig};
use lexer::token::TokenType;

let config = LexerConfig {
    keywords: vec!["if".to_string(), "else".to_string()],
};
let mut lexer = Lexer::new("x = 1 + 2", Some(config));
let tokens = lexer.tokenize().unwrap();

assert_eq!(tokens[0].type_, TokenType::Name);
assert_eq!(tokens[0].value, "x");
```

### 2. Grammar-driven lexer (`grammar_lexer` module)

A lexer that reads its rules from a `TokenGrammar` parsed from a `.tokens` file by the `grammar-tools` crate. Instead of hard-coding rules, it compiles grammar patterns into regexes and tries them in priority order.

```rust
use grammar_tools::token_grammar::parse_token_grammar;
use lexer::grammar_lexer::GrammarLexer;
use lexer::token::TokenType;

let grammar = parse_token_grammar(r#"
NAME   = /[a-zA-Z_][a-zA-Z0-9_]*/
NUMBER = /[0-9]+/
PLUS   = "+"
EQUALS = "="
"#).unwrap();

let tokens = GrammarLexer::new("x = 1 + 2", &grammar).tokenize().unwrap();
```

### Leading hash in indentation mode

A grammar that uses `mode: indentation` can discard a hash-prefixed comment
with a `skip:` rule such as `COMMENT = /#[^\r\n]*/`. The comment preserves
the indentation stack. Without a matching skip rule, a leading hash proceeds
through normal token matching and can be emitted by a rule like `HASH = "#"`.
An unrecognized hash or a zero-width skip match at that position returns a
`LexerError`. Indentation-mode token patterns must consume at least one
character when they match.

### Token flags: the gap before each token (F11)

Each token from the grammar-driven lexer records what was consumed between it
and the previous token, in `Token.flags`:

| Flag | Set when |
|------|----------|
| `TOKEN_PRECEDED_BY_SPACE` | anything was skipped: whitespace, a comment, a line break, a built-in `NEWLINE` token, a suppressed token |
| `TOKEN_PRECEDED_BY_NEWLINE` | that gap contains a line terminator (also inside a skipped multi-line comment, and after a built-in `NEWLINE` token) |

```text
source   flags on `-`   flags on `1`
f -1     SPACE          -
f - 1    SPACE          SPACE
f-1      -              -
```

This works the same with skip patterns, the built-in whitespace rule, F10
modes and indentation mode. Token types, values and positions do not change.
`NEWLINE`, `INDENT`, `DEDENT`, `EOF` and layout virtual tokens carry no flags.
The parser reads the flags through `.grammar` predicates such as
`@space_before` and `@no_newline_before`
(`code/specs/F11-grammar-token-adjacency-predicates.md`).

A fourth bit, `TOKEN_SYNTHETIC` (8), is never set by the lexer. The parser
sets it on the zero-width token that a `.grammar` `@asi(T, C…)` element
inserts, such as an automatically inserted `;`, so consumers can tell that
token from one written in the source.

### Line-start guards and refusals (LANG84 E1, E8)

`GrammarLexer` tries a definition marked `@line_start` only at offset 0 or
right after a `\n`, and one marked `@input_start` only at offset 0; a guard
never reorders definitions. In the F10 transition table, a rule's `if`
conditions (`space_before`, `space_after`, `line_start`) must all hold for it
to fire, and `-> refuse` turns the token into a `LexerError`:

```rust
let g = parse_token_grammar(
    "NAME = /[a-z]+/\nSLASH = \"/\"\nskip:\n  WS = /[ \\t]+/\n\
     transitions:\n  on SLASH if space_before && !space_after -> refuse\n",
)?;
assert!(GrammarLexer::new("a / b", &g).tokenize().is_ok()); // division
assert!(GrammarLexer::new("a /b", &g).tokenize().is_err()); // refused
```

A lexer ported in slices uses this to fail closed on what a later slice owns.

### One token at a time: snapshot, restore and mode overrides (F12)

`tokenize()` decides every context-dependent token before the parser
starts: is the `/` in `a / b / c` a division or the start of a regular
expression? F12 lets the parser correct a wrong guess. It pulls tokens one
at a time, takes a snapshot before each, and when the grammar expects a
different reading it rewinds and lexes that one token in another mode:

```rust
use lexer::grammar_lexer::{GrammarLexer, LEX_ERROR};

let mut lexer = GrammarLexer::new("a / b / c", &grammar);
let a = lexer.next_token_in_mode(None)?;          // NAME a
let before_slash = lexer.snapshot()?;
let guess = lexer.next_token_in_mode(None)?;      // REGEX "/ b /"
lexer.restore(&before_slash)?;
let slash = lexer.next_token_in_mode(Some("div"))?; // SLASH "/"
let b = lexer.next_token_in_mode(None)?;          // NAME b, mode unchanged
```

- `next_token_in_mode(None)` until EOF yields exactly `tokenize()`'s tokens,
  flags included: both run the same per-token step. After the end it keeps
  returning EOF.
- `Some(mode)` replaces the active group for that one token (and wins over
  the ES template-substitution override). The F10 transitions then run as
  usual on the real group stack.
- A `LexerSnapshot` holds the cursor, group stack, skip flag, lookbehind
  token, bracket depths, template-substitution depths, the pending F11 gap
  flags and whether a `LEX_ERROR` ended the stream. It is opaque, and a
  snapshot from another lexer is refused. Taking or restoring one is O(1)
  in time and memory: both stacks are persistent (snapshots share their
  nodes) and the lookbehind token is an `Rc`, so a parser can keep one per
  token even inside deeply nested `${ … }`.
- Text that does not lex is not an error here: one unmatched `char`, or a
  whole reserved word, comes back as a token whose `type_name` is
  `LEX_ERROR`. The parser fails only if it needs that token (the `parser`
  crate never consumes one). A `LEX_ERROR` ends the stream: every later
  call returns EOF just after it, without scanning, until a `restore`.
  Lexing on would be quadratic: in `'\'\'\…` each failed string attempt
  scans to the end of the source.
- An E8 `refuse` is still an error, and any error leaves the lexer as it
  was before the call, so asking again gives the same error instead of the
  token after the refused one.
- Standard mode only. Indentation and layout modes, on-token callbacks and
  post-tokenize hooks are refused, and one lexer cannot mix `tokenize()` (or
  `tokenize_with_ranges()`) with this API. Pre-tokenize hooks run once, on
  first use. The refusal messages are public constants
  (`INCREMENTAL_UNSUPPORTED_MESSAGE` and friends).

- `offset()` is the number of characters consumed so far, skipped trivia
  included; the parser's re-lexing source charges its work by it.
  `GrammarLexer::new_owned(String, &grammar)` builds a lexer that owns its
  source (`GrammarLexer<'static>`), for a parser that keeps the lexer.
- Rewinding is cheap: this API caches what each scan found, by position
  and group (and skip matches by position), so a parser that restores and
  re-lexes the same text never makes the regex engine read it again. A
  pattern that reads far ahead and fails (an unterminated string or
  comment) costs its scan once per group, not once per rewind.
  `tokenize()` does not use the cache.

See `code/specs/F12-parser-driven-lexical-goals.md` §2.

## Token types

The lexer recognizes these token types:

| Category    | Tokens                                          |
|-------------|--------------------------------------------------|
| Values      | NAME, NUMBER, STRING, KEYWORD                    |
| Arithmetic  | PLUS, MINUS, STAR, SLASH                         |
| Assignment  | EQUALS, EQUALS_EQUALS                            |
| Grouping    | LPAREN, RPAREN, LBRACE, RBRACE, LBRACKET, RBRACKET |
| Punctuation | COMMA, COLON, SEMICOLON, DOT, BANG               |
| Structure   | NEWLINE, EOF                                     |

## Dependencies

- `grammar-tools` — provides the `TokenGrammar` type for the grammar-driven lexer
- `regex` — used by the grammar-driven lexer to compile token patterns

## How it fits in the stack

```
.tokens file  -->  grammar-tools  -->  TokenGrammar  -->  grammar_lexer  -->  tokens
source code   -->  tokenizer (hand-written)           -->  tokens
tokens        -->  parser (next layer)                -->  AST
```

## Running tests

```
cargo test -p lexer -- --nocapture
```

## Exact source ranges (CV04a)

`GrammarLexer::tokenize_source_with_ranges(source, &grammar, LexicalLimits::default())`
returns a snapshot borrowing the inspected UTF8 buffer. `tokens()` preserves the
ordinary token stream; `pieces()` partitions raw bytes into accepted token,
skipped trivia and terminal zero-width EOF ranges. Quotes and escapes are
measured before Token value processing. Positions independently report zero-based
byte/scalar/UTF16 offsets and ECMAScript line/scalar/UTF16 columns; existing
one-based Token locations are preserved.

```rust
use grammar_tools::token_grammar::parse_token_grammar;
use lexer::grammar_lexer::GrammarLexer;
use lexer::lexical::{validate_lexical_partition, LexicalLimits};
let grammar = parse_token_grammar("NAME = /[a-z]+/").unwrap();
let snapshot = GrammarLexer::tokenize_source_with_ranges("x", &grammar, LexicalLimits::default()).unwrap();
assert_eq!(snapshot.pieces()[0].range.end.byte_offset, 1);
validate_lexical_partition(snapshot.source(), snapshot.tokens().len(), snapshot.pieces(), LexicalLimits::default()).unwrap();
```

Detached partition validation checks coordinates, coverage and ordinals against
supplied bytes in one forward walk. It does not authenticate content identity or
recognize grammar categories. Capture requires a fresh standard lexer and rejects
callbacks, pre/post hooks, indentation/layout and reuse before their execution.
Standalone handwritten/DFA APIs retain their existing behavior and make no new
range claim. Defaults cap source at 8 MiB, descriptors at 262144/64 MiB and cursor
work at 32 Mi units. Lower limits can be supplied; excessive configuration rejects.
This API adds no raw-source copies, required Token fields or dependencies.
