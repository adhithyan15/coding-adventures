# Grammar Tools

**Declarative grammar definitions for lexers and parsers** — define language syntax in plain text files, validate them, and use them to drive code generation.

## What this package does

Grammar Tools provides two complementary file formats for describing programming language syntax:

1. **`.tokens` files** — define the *lexical* grammar: what tokens (words) exist in the language. Each line maps a token name to either a regex pattern or a literal string. There is also a `keywords:` section for reserved words.

2. **`.grammar` files** — define the *syntactic* grammar in EBNF notation: how tokens combine to form valid programs. Rules reference tokens by their UPPERCASE names from the `.tokens` file and other rules by lowercase names.

The package parses both formats, validates them individually, and cross-validates them together to ensure every token reference in the grammar actually exists in the token definitions, and warns about tokens that are defined but never used.

## Why two files?

Separating lexical and syntactic grammars mirrors how real compilers work. The lexer (scanner) handles character-level pattern matching — recognizing that `123` is a number and `while` is a keyword. The parser handles structure — recognizing that `while x > 0:` is a loop header. By defining both in declarative files rather than hand-coding them, we can:

- **Validate grammars before generating code** — catch typos and missing rules early
- **Generate lexers and parsers for multiple target languages** — same `.tokens` and `.grammar` files can produce Python, Ruby, and TypeScript implementations
- **Reason about the grammar** — compute FIRST/FOLLOW sets, detect ambiguities, identify left recursion

## Background: EBNF and grammar notation

EBNF (Extended Backus-Naur Form) is a notation for describing context-free grammars. It extends BNF with three conveniences:

| Notation    | Meaning                  | Example                          |
|-------------|--------------------------|----------------------------------|
| `{ x }`     | Zero or more repetitions | `{ statement }` — any number of statements |
| `[ x ]`     | Optional (zero or one)   | `[ ELSE block ]` — optional else clause |
| `( x \| y )` | Grouping with choice     | `( PLUS \| MINUS )` — either operator |

This is the same family of notation used by ANTLR, Yacc/Bison, and language specifications (Python, SQL, etc.).

## The chicken-and-egg problem

There is an amusing bootstrapping problem here: we need a parser to read `.grammar` files, but `.grammar` files define parsers. We solve this the same way every grammar tool does — the grammar file parser is hand-written using recursive descent. It is a small, self-contained parser that understands EBNF notation directly. Once we can read `.grammar` files, we can use them to *generate* parsers for arbitrary languages.

This is exactly how tools like ANTLR and Yacc work: they are hand-written parsers that read grammar descriptions and produce parsers as output.

## Comparison to existing tools

| Tool         | Lexer grammar | Parser grammar | This package     |
|--------------|---------------|----------------|------------------|
| Lex/Flex     | `.l` files    | —              | `.tokens` files  |
| Yacc/Bison   | —             | `.y` files     | `.grammar` files |
| ANTLR        | Combined `.g4`| Combined `.g4` | Separate files   |

We keep the files separate for clarity and because different target languages may share a parser grammar but need different lexer patterns (e.g., string escaping rules differ).

## File format: `.tokens`

```
# Comments start with #
NAME   = /[a-zA-Z_][a-zA-Z0-9_]*/
PLUS   = "+"
NUMBER = /[0-9]+/

keywords:
  if
  else
  while
```

- `TOKEN_NAME = /regex/` — regex pattern
- `TOKEN_NAME = "literal"` — literal string (auto-escaped for regex use)
- `keywords:` section — names that are reserved (matched as NAME but reclassified)
- Order matters: first match wins

## File format: `.grammar`

```
program    = { statement } ;
statement  = assignment | expression_stmt ;
assignment = NAME EQUALS expression NEWLINE ;
expression = term { ( PLUS | MINUS ) term } ;
term       = NUMBER | NAME | LPAREN expression RPAREN ;
```

- `rule_name = body ;` — each rule ends with a semicolon
- UPPERCASE names reference tokens from the `.tokens` file
- lowercase names reference other grammar rules (can be recursive)
- `|` for alternation, `{ }` for repetition, `[ ]` for optional, `( )` for grouping

### The `relex:` section (F12)

Some tokens cannot be read without knowing where the parser is: in
ECMAScript, `/` starts a regular expression where an expression may begin
and is division everywhere else. The lexer guesses; a `relex:` section tells
the parser how to correct a wrong guess
([F12](../../../specs/F12-parser-driven-lexical-goals.md)):

```
relex:
  SLASH  from REGEX                 in mode div
  REGEX  from SLASH | SLASH_EQUALS  in mode default

expr = term { SLASH term } ;
```

"When the grammar expects `SLASH` and finds a `REGEX`, lex that token again
in lexer mode `div`." Modes are the `.tokens` file's pattern groups (or
`default`). The section starts at a line that is exactly `relex:` and runs
over the indented, blank and comment lines after it; its lines are blanked
before the rules are read, so line numbers stay right.

- `parse_parser_grammar` puts the rules in `ParserGrammar.relex` (a list of
  `RelexRule(target, sources, mode, line_number)`); it is `None` when the
  file has no section, so every other grammar is unchanged.
- Refused, with the same messages as the TypeScript, Rust and Go ports:
  malformed lines, a second section, a target among its sources, `EOF` or
  `LEX_ERROR` in a rule, a `(target, source)` pair declared twice, more than
  4096 rules, 64 sources or 4096 characters per line. Python also caps the
  section at 4096 (target, source) pairs in all (`MAX_RELEX_PAIRS`), since
  the first two caps multiply to 262,144.
- `validate_parser_grammar(g, token_names)` reports relex terminals missing
  from `token_names`; `cross_validate` also reports modes that are neither
  `default` nor a group of the `.tokens` file.
- `compile_parser_grammar` emits `relex=[...]` only for a grammar that has
  the section, so compiled copies of every other grammar are byte-identical.
  Every value it renders must be exactly `str` (or, for the line number,
  `int`), so a hand-built rule cannot write code into the generated file.
- Only a parser that pulls tokens lazily (`GrammarParser.with_lexer` in the
  `parser` package) applies the rules.

## Installation

```bash
uv add coding-adventures-grammar-tools
```

## Usage

```python
from grammar_tools import (
    parse_token_grammar,
    parse_parser_grammar,
    validate_token_grammar,
    validate_parser_grammar,
    cross_validate,
)

# Parse a .tokens file
token_grammar = parse_token_grammar(open("my_lang.tokens").read())
warnings = validate_token_grammar(token_grammar)

# Parse a .grammar file
parser_grammar = parse_parser_grammar(open("my_lang.grammar").read())
warnings = validate_parser_grammar(parser_grammar, token_grammar.token_names())

# Cross-validate both together
issues = cross_validate(token_grammar, parser_grammar)
```

## Compile Grammars

The package can also embed parsed grammars into Python modules so runtimes can
import native data structures instead of opening grammar files at startup.

```bash
cd code/grammars

grammar-tools compile-tokens algol/algol60.tokens \
  -o ../packages/python/algol-lexer/src/algol_lexer/_grammar.py

grammar-tools compile-grammar algol/algol60.grammar \
  -o ../packages/python/algol-parser/src/algol_parser/_grammar.py
```

Omit `-o` to write the generated module to stdout.
