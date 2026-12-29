# Parser

**Layer 7 of the computing stack** — builds abstract syntax trees from token streams.

## What this package does

Builds abstract syntax trees (ASTs) from token streams using recursive descent parsing:

| Feature | Description |
|---------|-------------|
| Recursive descent | Top-down parsing strategy, one function per grammar rule |
| Operator precedence | Correctly handles precedence and associativity |
| Expression parsing | Parses arithmetic expressions with +, -, *, / |
| Statement parsing | Parses assignments and expression statements |
| AST construction | Produces a tree representation suitable for compilation |
| Grammar-driven mode | Reads .grammar files to parse any language |

## Where it fits

```
Logic Gates -> Arithmetic -> CPU -> ARM -> Assembler -> Lexer -> [Parser] -> Compiler -> VM
```

This package is used by the **bytecode-compiler** package to generate bytecode from the AST.

## Two parsers in one package

### 1. Hand-written Parser (`Parser`)

Uses recursive descent with specific AST node types (`NumberLiteral`, `BinaryOp`, etc.). Great for learning and for cases where you want typed AST nodes.

### 2. Grammar-driven Parser (`GrammarParser`)

Reads grammar rules from a `.grammar` file (via `grammar-tools`) and produces generic `ASTNode` trees. Language-agnostic — swap the grammar file to parse a different language.

## Installation

```bash
npm install @coding-adventures/parser
```

## Usage

### Hand-written parser

```typescript
import { Parser } from "@coding-adventures/parser";
import type { Token } from "@coding-adventures/lexer";

const tokens: Token[] = [
  { type: "NAME", value: "x", line: 1, column: 1 },
  { type: "EQUALS", value: "=", line: 1, column: 3 },
  { type: "NUMBER", value: "42", line: 1, column: 5 },
  { type: "EOF", value: "", line: 1, column: 7 },
];
const parser = new Parser(tokens);
const ast = parser.parse();
// ast.kind === "Program"
// ast.statements[0].kind === "Assignment"
```

### Grammar-driven parser

```typescript
import { parseParserGrammar, parseTokenGrammar } from "@coding-adventures/grammar-tools";
import { grammarTokenize } from "@coding-adventures/lexer";
import { GrammarParser } from "@coding-adventures/parser";
import { readFileSync } from "fs";

const tokenGrammar = parseTokenGrammar(readFileSync("python.tokens", "utf-8"));
const grammar = parseParserGrammar(readFileSync("python.grammar", "utf-8"));
const tokens = grammarTokenize("x = 1 + 2", tokenGrammar, {
  preserveSourceInfo: true,
});
const parser = new GrammarParser(tokens, grammar, {
  preserveSourceInfo: true,
});
const ast = parser.parse();
// ast.ruleName === "program"
```

### Token adjacency (F11)

The grammar below accepts `a. b` and refuses `a.b`.

```text
program = NAME @space_after_next DOT NAME ;
```

`@space_after_next` tests the gap after the next token, which is the dot
here. The predicate consumes zero tokens and adds no children to the tree.
Pass `{ preserveTokenGaps: true }` to the lexer for both token arrays and lazy
token sources. In grammars that treat newlines as insignificant, a skipped
`NEWLINE` also counts as a line break in the gap.
[Token-adjacency specification](../../../specs/F11-grammar-token-adjacency-predicates.md)

### Re-reading tokens the lexer guessed wrong (F12)

Some tokens depend on where the parser is: in ECMAScript `/` starts a
regular expression where an expression may begin and is division
elsewhere. Build the parser from the lexer instead of a token array, and
the grammar's `relex:` rules correct the lexer's first guess:

```typescript
import { GrammarLexer } from "@coding-adventures/lexer";
import { GrammarParser } from "@coding-adventures/parser";

// grammar has:  relex:
//                 SLASH from REGEX in mode div
const ast = GrammarParser.withLexer(new GrammarLexer(source, tokenGrammar), grammar).parse();
```

The parser pulls tokens one at a time through a `LexerTokenSource`. When
it expects `SLASH` and finds a `REGEX`, it re-reads that token in mode
`div` (it peeks first, and commits only a reading that fits); the rest
of the file is re-read as the parser reaches it. If the
path that needed the re-read fails, the re-read is undone and memoized
results computed from the original tokens come back, so other alternatives
see the original tokens and nothing is recomputed. Attempts are capped at
`4 x relexable tokens + 64`; past that the parse fails rather than guess.
A grammar without relex rules parses exactly as it does from a token array.

Caveats for grammar authors and callers:

- Re-reads made inside a lookahead are undone with it, so `&( SLASH )`
  succeeds where the token could be re-read as `SLASH`, even if the stream
  the parse keeps has a `REGEX` there. Do not rely on a positive lookahead
  as a guard that a security decision depends on.
- Re-reading also has a work budget: once anything was re-read, every
  parser step, token lexed (and the characters it consumed) and memo entry
  moved counts, up to `RELEX_WORK_FACTOR x rules x tokens seen +
  RELEX_CHAR_FACTOR x characters seen + RELEX_WORK_BASE`. Readings are
  cached, so retrying a position does not lex it again.
  `parser.relexStats()` shows the attempts, work and budget. A parser
  built `withLexer` is single-use.
- Deep nesting is refused, not overflowed: see the next section.

### Nesting limit

The parser is recursive descent, so how deep its calls go is chosen by the
input: `((((...))))` a few kilobytes long used to exhaust the JavaScript
stack with `RangeError: Maximum call stack size exceeded`. Now three
bounds hold, and past any of them `parse()` throws an ordinary
`GrammarParseError`:

- at most `DEFAULT_MAX_RULE_DEPTH` (256) rules open at once;
- at most `DEFAULT_MAX_RULE_DEPTH * FRAMES_PER_RULE` (256 x 5 = 1,280) of
  the parser's own stack frames. This is the bound that keeps the stack
  safe: between one rule and the next the parser holds a frame for every
  grammar element on the path, so how much stack a rule level costs
  depends on how the grammar is written;
- no tree taller than 256 nodes (a left-recursive rule grows its tree in
  a loop, so the height is checked separately).

```typescript
import { DEPTH_EXCEEDED_MESSAGE, GrammarParseError } from "@coding-adventures/parser";

try {
  parser.parse();
} catch (e) {
  if (e instanceof GrammarParseError && e.depthExceeded) {
    // e.message: "Parse error at 1:257: input nests deeper than the supported limit (256)"
  }
}
```

- The refusal is fatal for the whole parse. It is never cached or
  backtracked past, so no other alternative, optional, repetition or
  negative lookahead can turn input nested too deep for one reading into
  a success with a different tree. Calling `parse()` again throws the same
  error.
- A packrat memo hit opens no rule: it replays a result without
  descending, so it is answered exactly as without the limit.
- No rule count alone is safe: with the frame bound removed, Node's
  default 984 KB stack overflowed at anything from 79 open rules (a
  synthetic grammar with 40 wrapper elements per rule level) through 774
  (q's `if` nesting) and 943 (a left-recursive grammar) to 1,313 (ruby).
  Counted in frames, every grammar measured overflowed at 6,783 or more
  on x64 Linux and 5,819 or more on a macOS arm64 runner, so 1,280 frames
  leaves 4.5 times headroom. A test re-measures this on
  every run, for synthetic wrapper grammars, a left-recursive grammar and
  the widest in-repo grammars, and fails below four times. See the
  comments on `DEFAULT_MAX_RULE_DEPTH` and `FRAMES_PER_RULE`.
- On deep enough nesting, the frame bound usually binds first: a grammar
  written `alternation -> sequence -> rule reference` spends 7 frames per
  rule, so JSON arrays stop at 90 nested arrays (184 rules), q's `if`
  nesting at 104 rules, and csharp 7.0 and ruby parentheses at 226 and 232
  rules. Real code needs far less: the deepest of 696
  ES2025 corpus files needs 54 rules and 306 frames.
- `new GrammarParser(tokens, grammar, { maxRuleDepth: 64 })` (or the same
  option to `withLexer`) lowers both counts (to 64 rules and 320 frames).
  It cannot be raised: a higher value is only safe on a bigger stack,
  which the parser cannot check.
- The limits count rules and frames, not brackets. A grammar spends
  several rules per level of source nesting (21 per parenthesis in
  TypeScript ts5.8).
- Depth bounds the height of the tree, not its width: a flat repetition of
  a million items is one node with a million children. Bound breadth
  separately if a consumer folds it into a deep structure.

## AST Node Types

### Hand-written parser

| Type | Description | Example |
|------|-------------|---------|
| `NumberLiteral` | Numeric literal | `42` |
| `StringLiteral` | String literal | `"hello"` |
| `Name` | Variable reference | `x` |
| `BinaryOp` | Binary operation | `1 + 2` |
| `Assignment` | Variable assignment | `x = 42` |
| `Program` | Root node | Contains all statements |

### Grammar-driven parser

| Type | Description |
|------|-------------|
| `ASTNode` | Generic node with `ruleName`, `children`, and optional source spans |

When `preserveSourceInfo` is enabled on `GrammarParser`, grammar-driven AST
nodes also retain:

- `startOffset` / `endOffset`
- `firstTokenIndex` / `lastTokenIndex`
- `leadingTrivia`

## Dependencies

- `@coding-adventures/lexer` — Token types and tokenization
- `@coding-adventures/grammar-tools` — Grammar file parsing (for grammar-driven mode)

## Spec

See [07-parser.md](../../../specs/03-parser.md) for the full specification.
