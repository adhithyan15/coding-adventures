# @coding-adventures/grammar-tools

Define and validate `.tokens` and `.grammar` file formats for grammar-driven lexer and parser generation.

## What is this?

This package provides parsers and validators for two declarative file formats used to describe programming language syntax:

- **`.tokens` files** define the lexical grammar (what tokens exist)
- **`.grammar` files** define the syntactic grammar in EBNF (how tokens combine into valid programs)

Together, these files provide a complete, language-agnostic description of a programming language's surface syntax that can be used to generate lexers and parsers for any target language.

## Where it fits in the stack

```
.tokens file  -->  parseTokenGrammar()   -->  TokenGrammar
                                                   |
                                            crossValidate()
                                                   |
.grammar file -->  parseParserGrammar()  -->  ParserGrammar
```

The grammar-tools package is the foundation layer for the grammar-driven compiler pipeline. It reads and validates the specification files that describe a language, producing structured data that downstream tools (lexer generators, parser generators) consume.

## Usage

```typescript
import {
  parseTokenGrammar,
  parseParserGrammar,
  crossValidate,
  validateTokenGrammar,
  validateParserGrammar,
  tokenNames,
} from "@coding-adventures/grammar-tools";

// Parse a .tokens file
const tokenGrammar = parseTokenGrammar(`
  NUMBER = /[0-9]+/
  PLUS   = "+"
  NAME   = /[a-zA-Z_][a-zA-Z0-9_]*/

  keywords:
    if
    else
    while
`);

// Parse a .grammar file
const parserGrammar = parseParserGrammar(`
  expression = term { PLUS term } ;
  term       = NUMBER | NAME ;
`);

// Validate each individually
const tokenIssues = validateTokenGrammar(tokenGrammar);
const parserIssues = validateParserGrammar(
  parserGrammar,
  tokenNames(tokenGrammar)
);

// Cross-validate: check that grammars are consistent with each other
const crossIssues = crossValidate(tokenGrammar, parserGrammar);
```

## API

### Token Grammar

- `parseTokenGrammar(source: string): TokenGrammar` -- Parse a `.tokens` file
- `validateTokenGrammar(grammar: TokenGrammar): string[]` -- Lint a parsed token grammar
- `tokenNames(grammar: TokenGrammar): Set<string>` -- Get all defined token names
- F10 `transitions:` actions: `set-mode M`, `push G`, `pop`, `enable-skip`,
  `disable-skip`, and the bracket-scoped regions `open-region G on
  paren|bracket|brace` and `close-region` (parsed as `open_region` with a
  `bracket` key, and `close_region`). `REGION_BRACKETS` lists the kinds;
  `MAX_REGION_FRAMES` (256) is the nesting cap lexers enforce.

### Parser Grammar

- `parseParserGrammar(source: string): ParserGrammar` -- Parse a `.grammar` file
- `validateParserGrammar(grammar, tokenNames?): string[]` -- Lint a parsed parser grammar
- `ruleNames(grammar: ParserGrammar): Set<string>` -- Get all defined rule names
- `grammarTokenReferences(grammar): Set<string>` -- Get all referenced token names
- `grammarRuleReferences(grammar): Set<string>` -- Get all referenced rule names

### Cross-Validation

- `crossValidate(tokenGrammar, parserGrammar): string[]` -- Check consistency between grammars

### Warrant byte patterns

`compileByteTokenPattern` is a build-time input to Warrant scanner generation.
It lowers a parsed definition to ordered byte operations using the bounded
dialect in [VER04za §5.2](../../../specs/VER04za-warrant-generated-parsers.md#52-typescript-byte-pattern-compilation).

```typescript
import {
  compileByteTokenMachineSource,
  compileByteTokenPattern,
  parseTokenGrammar,
} from "@coding-adventures/grammar-tools";

const grammar = parseTokenGrammar('NAME = /[A-Za-z_][A-Za-z_0-9]*/');
const program = compileByteTokenPattern(grammar.definitions[0]);
const typescript = compileByteTokenMachineSource([
  ...grammar.skipDefinitions,
  ...grammar.definitions,
]);
```

`program.entry` identifies the first operation. A split tries `first` before
`second`. The emitter uses this ordering to retain leftmost alternatives and
greedy repetitions. The emitted TypeScript exports `BYTE_TOKEN_START`,
`advanceByteToken`, and `acceptedByteToken`. Acceptance gives the index of the
definition in the supplied order. The document scanner accounts for
checkpoints and scan work and preserves UTF-8 byte boundaries.

### Program

The package also ships a CLI-builder-backed `grammar-tools` program for
compiling grammar files into static TypeScript modules:

```bash
grammar-tools compile path/to/lang.tokens --out src/generated/token-grammar.ts
grammar-tools compile path/to/lang.grammar --out src/generated/parser-grammar.ts
grammar-tools compile-tokens path/to/lang.tokens --out src/generated/token-grammar.ts
grammar-tools compile-grammar path/to/lang.grammar --out src/generated/parser-grammar.ts
```

`compile` infers the grammar kind from `.tokens` or `.grammar`. Use
`--kind tokens` or `--kind grammar` when compiling from a non-standard file
extension.

### Relex rules (F12)

A `.grammar` file may carry a `relex:` section: grammar data that tells the
parser how to correct the lexer's first guess for context-dependent tokens.

```text
relex:
  SLASH from REGEX                in mode div
  REGEX from SLASH | SLASH_EQUALS in mode default
```

"When the grammar expects SLASH and finds a REGEX, lex that token again in
mode `div`." Modes are the lexer's pattern groups. `parseParserGrammar`
puts the rules in `grammar.relex` (absent when there is no section, so other
grammars are unchanged), `crossValidate` checks every token and mode against
the `.tokens` file, and `compileParserGrammar` emits them. The parser
applies them only when built with `GrammarParser.withLexer`. Limits:
`MAX_RELEX_RULES` rules, `MAX_RELEX_FROM` sources per rule, and one rule per
(expected, found) pair. See `code/specs/F12-parser-driven-lexical-goals.md`.

## Grammar Element Types

The parser grammar AST uses TypeScript discriminated unions. Each node has a `type` field:

| Type | Description |
|------|-------------|
| `rule_reference` | Reference to another grammar rule (lowercase name) |
| `token_reference` | Reference to a token type (UPPERCASE name) |
| `literal` | A literal string match `"..."` |
| `sequence` | Elements that must appear in order: `A B C` |
| `alternation` | Choice between alternatives: `A \| B \| C` |
| `repetition` | Zero-or-more: `{ x }` |
| `optional` | Optional: `[ x ]` |
| `group` | Explicit grouping: `( x )` |
| `adjacency_predicate` | Check the gap at or after the next token without consuming tokens |

### Token adjacency (F11)

Write `@space_before`, `@newline_before`, or `@space_after_next`
to test a token gap. Each has a `no_` form. The compiled grammar retains
the predicate as an element, so grammar-driven parsers can use it directly.
Validation rejects a repetition that contains a predicate and can succeed
repeatedly without consuming input.
[Token-adjacency specification](../../../specs/F11-grammar-token-adjacency-predicates.md)

## Development

```bash
npm install
npm test
npm run test:coverage
```
