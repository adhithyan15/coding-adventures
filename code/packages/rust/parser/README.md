# Parser (Rust)

A Rust crate providing two parser implementations: a hand-written recursive descent parser for a Python subset, and a grammar-driven universal parser that can parse any language from a `.grammar` file specification.

## How it fits in the stack

```
Source code
    |
    v
[Lexer] -----> Token stream
    |
    v
[Parser] ----> Abstract Syntax Tree (AST)
    |
    v
[Compiler / Interpreter / Formatter]
```

The parser sits between the lexer (which produces tokens) and downstream tools (which consume the AST). It depends on:

- **lexer** -- provides `Token`, `TokenType`, and the `Lexer` tokenizer
- **grammar-tools** -- provides `ParserGrammar` and `GrammarElement` for grammar-driven parsing

## Two parsers, two approaches

### 1. Hand-written recursive descent parser (`parser::parser`)

Grammar rules are encoded directly as Rust functions. Each grammar rule becomes a method that calls other methods recursively:

```rust
use lexer::tokenizer::Lexer;
use parser::parser::Parser;
use parser::ast::ASTNode;

let mut lexer = Lexer::new("x = 1 + 2 * 3", None);
let tokens = lexer.tokenize().unwrap();
let mut parser = Parser::new(tokens);
let ast = parser.parse().unwrap();
// ast is: Program([Assignment { target: "x", value: BinaryOp(1 + BinaryOp(2 * 3)) }])
```

Produces typed AST nodes with Rust enum variants: `Number`, `String`, `Name`, `BinaryOp`, `Assignment`, `ExpressionStmt`, `Program`.

### 2. Grammar-driven parser (`parser::grammar_parser`)

Reads grammar rules from a `ParserGrammar` (parsed from a `.grammar` file by the `grammar-tools` crate) and uses backtracking to match tokens against the grammar:

```rust
use lexer::tokenizer::Lexer;
use grammar_tools::parser_grammar::{ParserGrammar, GrammarRule, GrammarElement};
use parser::grammar_parser::GrammarParser;

let mut lexer = Lexer::new("1 + 2", None);
let tokens = lexer.tokenize().unwrap();
let grammar = /* parsed from .grammar file */;
let mut parser = GrammarParser::new(tokens, grammar);
let ast = parser.parse().unwrap();
// ast is: GrammarASTNode { rule_name: "expression", children: [...] }
```

Produces generic AST nodes where each node has a rule name and a list of children (nested nodes or raw tokens).

#### Token-adjacency predicates (F11)

`@space_before`, `@no_space_before`, `@newline_before`, `@no_newline_before`,
`@space_after_next` and `@no_space_after_next` are zero-width elements that
test the gap in front of the next token, using the lexer's token flags:

```text
statement    = command_call | expression ;
command_call = NAME @space_before MINUS @no_space_before NUMBER ;  # `f -1`
expression   = NAME { MINUS NUMBER } ;                             # `f - 1`, `f-1`
```

They never move the cursor or add children, record no expectation in error
messages, and work under `[ ]`, `{ }`, alternation and `&`/`!`. When newlines
are insignificant, `NEWLINE` tokens in front of the next token count as a line
break. Using them does not make a grammar newline-significant. They read only
tokens at the cursor, so packrat memoization stays exact.

#### Automatic insertion: `@asi(T, C…)` (F11)

```text
expression_statement = expression statement_end ;
statement_end        = SEMICOLON | @asi(SEMICOLON, RBRACE) ;
```

`@asi` inserts a zero-width `T` token. It does so when a line break precedes
the next token, when that token is one of the closers, or at the end of the
input:

| Source | Statement tokens |
| --- | --- |
| `a; b` | `a` `;` · `b` + synthetic `;` |
| `a ⏎ b` | `a` + synthetic `;` · `b` + synthetic `;` |
| `{ a }` | `a` + synthetic `;` before `}` |
| `a b` | error: Expected SEMICOLON |

The synthetic token has the type fields the lexer would give `T`, an empty
`value`, and the next token's position. Its `flags` are
`Some(TOKEN_SYNTHETIC)`. Node spans skip it.

`@asi` runs only after the expression has consumed all it can, so `a ⏎ (b)`
is still a call. A failed `@asi` records no expectation. A finished tree may
hold at most one synthetic token per input token, and more is an
"automatic insertion budget exceeded" error.

#### Recursion-depth guard (opt-in)

The grammar-driven parser is recursive descent: nested rule references recurse
once per nesting level, so pathological input (e.g. `((((…))))` or `[[[…]]]`)
can overflow the native call stack — an *uncatchable* process abort. The parser
offers a depth guard that turns this into a normal, recoverable
`GrammarParseError` ("input nests deeper than the supported limit"), but it is
**opt-in**: `GrammarParser::new` defaults to *unlimited* depth.

```rust
// Untrusted input on the default stack → dial in the DoS backstop:
let mut parser = GrammarParser::new(tokens, grammar)
    .with_max_depth(DEFAULT_MAX_RULE_DEPTH); // 128
```

The guard is opt-in because a single global cap is unsound: **rule-chain depth
≠ source-nesting depth**. A rich grammar (e.g. Wolfram) spends dozens of
rule-frames per source-nesting level, so a cap low enough to stay below the
native-stack overflow point (~200 frames) would reject legitimate *moderate*
nesting — and it would preempt frontends that already guard themselves on an
enlarged stack (e.g. `python-to-semantic-ir`) and rely on their *lowerer's* own
depth check. `DEFAULT_MAX_RULE_DEPTH` (128) is the recommended value for
JS-shaped grammars, where the expression rule-chain is shallow; closurec opts in
at that value and degrades over-deep input to WHITESPACE_ONLY.

## Hostile input

`GrammarParser` is a trust boundary, so it is written to return an `Err` (or a
correct `Ok`) for any token stream, never to panic, hang or overflow:

- **Depth.** The default recursion cap stays unbounded; every frontend must
  call `with_max_depth`. `tests/depth_cap_audit.rs` fails when a crate in this
  workspace constructs a `GrammarParser` without it.
- **Deep trees.** `GrammarASTNode` has an iterative `Drop`, `Clone` and
  `PartialEq`, a depth-bounded `Debug` (`DEBUG_MAX_DEPTH`), and iterative
  `walk_ast`, `find_nodes` and `collect_tokens`. Because the type implements
  `Drop`, move fields out with `std::mem::take`, not by destructuring.
- **Memo.** The packrat memo has a ceiling (`MAX_MEMO_ENTRIES_PER_TOKEN` per
  token, adjustable with `with_max_memo_entries`); exceeding it is a
  fail-closed `Err` (`memo_limit_exceeded()`).
- **Edge streams.** Empty and EOF-only streams, streams without EOF,
  left-recursive grammars and repetitions of a body that can match empty all
  terminate.

## Supported language subset

The hand-written parser handles:

- **Expressions**: arithmetic with `+`, `-`, `*`, `/` and parentheses
- **Literals**: numbers, strings, variable names
- **Statements**: assignments (`x = expr`) and expression statements
- **Programs**: sequences of statements separated by newlines
- **Operator precedence**: `*`/`/` bind tighter than `+`/`-`

## Running tests

```bash
cargo test -p parser -- --nocapture
```
