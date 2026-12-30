# @coding-adventures/lexer

Tokenizer/scanner that breaks source code into a stream of tokens — Layer 6 of the computing stack.

## What It Does

A **lexer** (also called a **tokenizer** or **scanner**) is the very first phase of understanding a programming language. Before a computer can execute code like `x = 1 + 2`, it needs to break that raw text into meaningful chunks called **tokens**.

Given the input `x = 1 + 2`, the lexer produces:

```
NAME("x")  EQUALS("=")  NUMBER("1")  PLUS("+")  NUMBER("2")  EOF
```

Each token has a **type** (what kind of thing it is), a **value** (the actual text), and a **position** (line and column numbers for error reporting).
Formatter-oriented callers can also opt into richer source preservation so
comments, whitespace, and exact offsets survive lexing.

## Two Lexer Implementations

This package provides two lexer implementations that produce identical output:

### 1. Hand-Written Lexer (`tokenize`)

A character-by-character scanner with hardcoded dispatching logic. This is the **reference implementation** — clear, well-documented, and easy to step through in a debugger.

```typescript
import { tokenize } from "@coding-adventures/lexer";

const tokens = tokenize("x = 1 + 2");
// [{ type: "NAME", value: "x", line: 1, column: 1 }, ...]

// With language-specific keywords:
const tokens = tokenize("if x == 1", {
  keywords: ["if", "else", "while", "def", "return"],
});
```

### 2. Grammar-Driven Lexer (`grammarTokenize`)

A regex-based lexer driven by a `.tokens` grammar file. This is the **flexible alternative** — language-agnostic, data-driven, and extensible.

```typescript
import { readFileSync } from "fs";
import { parseTokenGrammar } from "@coding-adventures/grammar-tools";
import { grammarTokenize } from "@coding-adventures/lexer";

const grammar = parseTokenGrammar(readFileSync("python.tokens", "utf-8"));
const tokens = grammarTokenize("x = 1 + 2", grammar);

// Rich source mode for formatter pipelines:
const richTokens = grammarTokenize("  // lead\nx = 1", grammar, {
  preserveSourceInfo: true,
});

// Bound output growth while tokenizing untrusted input (EOF counts too):
const boundedTokens = grammarTokenize(source, grammar, { maxTokens: 50_000 });
```

#### One token at a time (F12)

`tokenize()` lexes the whole file up front, so a wrong guess about a
context-dependent token (is `/` a regular expression or a division?) is fixed
before the parser sees it. `GrammarLexer` can instead hand out one token at a
time and go back, so a parser can ask for a different reading where the
grammar needs one (spec F12, `code/specs/F12-parser-driven-lexical-goals.md`):

```typescript
import { GrammarLexer, LEX_ERROR } from "@coding-adventures/lexer";

const lexer = new GrammarLexer("a / b / c", grammar);
lexer.nextToken();                 // NAME "a"
const before = lexer.snapshot();   // everything the next token depends on
lexer.nextToken();                 // REGEX "/ b /"  (the grammar's first guess)
lexer.restore(before);
lexer.nextToken("div");            // SLASH "/"      (this token only, in mode "div")
lexer.nextToken();                 // NAME "b"       (back in the active mode)
lexer.offset();                    // characters consumed so far
```

- `nextToken()` returns exactly the tokens `tokenize()` would, then EOF on
  every later call.
- A character that matches nothing becomes a `LEX_ERROR` token instead of an
  exception (a reserved word becomes one for the whole word): a wrong guess
  can run into text that only lexes under the right reading. No grammar rule
  matches `LEX_ERROR`, so a parser that reaches one must fail. `maxTokens`
  still throws.
- A `LEX_ERROR` ends the stream: every later call, in any mode, returns EOF
  just after it, without scanning, until `restore()`. Lexing on would be
  quadratic on text such as `'\'\'\…`, where each quote starts a string
  that scans to the end and fails. `snapshot().stoppedAtLexError` records it.
- `snapshot()` is O(1): the group stack is persistent and shared between
  snapshots, never copied, so one snapshot per token costs O(tokens) memory
  however deep the nesting. `snapshot().groupStack` is built on first read.
- `restore()` accepts only snapshots this lexer issued.
- On-token callbacks, post-tokenize hooks and indentation or layout modes
  need the whole stream, so these methods refuse them.

#### Regions scoped by brackets (F10)

A template substitution `` `a${ expr }b` `` ends at the `}` at the brace
depth where `${` opened it, whatever modes `expr` switched through. A grammar
says so with a region:

```
group template:
  TEMPLATE_MIDDLE = /\}[^`$]*\$\{/
  TEMPLATE_TAIL   = /\}[^`$]*`/
transitions:
  on TEMPLATE_HEAD   -> open-region template on brace, set-mode default
  on TEMPLATE_MIDDLE -> set-mode default
  on TEMPLATE_TAIL   -> close-region, set-mode div
```

`open-region` remembers the current depth for the named bracket kind
(`paren`, `bracket` or `brace`). Back at that depth, the region group is tried
first, on its own; anywhere deeper, a `{ ... }` inside the substitution is
read normally. Regions nest (a template inside a substitution), are part of a
`snapshot()`, and are capped at 256 open at once (`LexerError` past that).
The same shape covers `#{ }` in Ruby, `\( )` in Swift and `$( )` in shells.

## Token Format

Every token conforms to the `Token` interface:

```typescript
interface Token {
  type: string;    // e.g., "NAME", "NUMBER", "PLUS", "KEYWORD"
  value: string;   // e.g., "x", "42", "+", "if"
  line: number;    // 1-based line number
  column: number;  // 1-based column number
  flags?: number;  // Token metadata bitmask
  // Optional in rich source mode:
  startOffset?: number;
  endOffset?: number;
  endLine?: number;
  endColumn?: number;
  tokenIndex?: number;
  leadingTrivia?: Trivia[];
}
```

When `preserveSourceInfo` is enabled on `GrammarLexer` or `grammarTokenize()`,
the lexer also preserves named skip matches as `Trivia` values attached to the
next emitted token.

Pass `{ preserveTokenGaps: true }` to record gaps for grammar token-adjacency
predicates. The lexer sets `TOKEN_PRECEDED_BY_SPACE` on a matched token when
skipped trivia precedes it. `TOKEN_PRECEDED_BY_NEWLINE` marks a line terminator
in that gap. Snapshot restoration preserves pending gaps in incremental lexing.

## How It Fits in the Stack

The lexer sits between raw source code and the parser:

```
Source Code  -->  [Lexer]  -->  Token Stream  -->  [Parser]  -->  AST
```

The parser does not care which lexer produced the tokens — both implementations output the same `Token` objects, making them fully interchangeable.

## Development

```bash
npm install
npm test                   # Run tests
npm run test:coverage      # Run tests with coverage
npm run build              # Compile TypeScript
```

## Dependencies

- `@coding-adventures/grammar-tools` — Parses `.tokens` grammar files for the grammar-driven lexer.
