# coding-adventures-css-parser

A CSS parser for the coding-adventures project. This crate parses CSS source code into an Abstract Syntax Tree (AST) using the grammar-driven parser from the `parser` crate.

## How it works

This crate loads the `css.grammar` file and feeds it, along with tokens from the `css-lexer` crate, to the generic `GrammarParser`. The grammar file defines CSS's syntactic structure — stylesheets, rules, selectors, declarations, at-rules, and values — in a declarative EBNF format.

## How it fits in the stack

```
css.tokens       (grammar file)
       |
       v
css-lexer        (tokenizes CSS source → Vec<Token>)
       |
       v
css.grammar      (grammar file)
       |
       v
parser           (GrammarParser: builds AST from tokens + grammar)
       |
       v
css-parser       (THIS CRATE: wires everything together for CSS)
```

## Usage

```rust
use coding_adventures_css_parser::try_create_css_parser;

// Fails with the lexer's error on input that does not tokenize; never panics
let mut parser = try_create_css_parser("h1 { font-size: 16px; }").expect("lex failed");
let ast = parser.parse().expect("parse failed");
assert_eq!(ast.rule_name, "stylesheet");
```

## Grammar rules

The CSS grammar covers:

- **stylesheet** — the top-level rule, a sequence of rules
- **rule** — either a qualified rule or an at-rule
- **qualified_rule** — selector list + declaration block
- **at_rule** — at-keyword + prelude + block or semicolon
- **selector_list** — comma-separated selectors (type, class, ID, attribute, pseudo)
- **declaration** — property: value pairs
- **block** — curly-brace delimited content

## What is accepted

The last declaration of a block may omit its `;`. `.a .b` yields two
`compound_selector` nodes (a descendant), `.a.b` one, and so does `.a/**/.b`:
a comment is not whitespace.

There are two entry points:

- `try_create_css_parser(..).parse()` is strict: any grammar error refuses the
  whole stylesheet.
- `parse_css_recovering` is for untrusted stylesheets. It follows CSS Syntax
  Level 3 error recovery: a bad declaration, rule or at-rule is dropped alone
  and listed in `dropped`, an unclosed block runs to the end of input, and the
  only errors are the size limits. On a sheet the strict parser accepts it
  returns the identical tree.

Some valid CSS is still not in the grammar (#23270); the recovering parser
drops it. The lexer's size limits apply, and nesting is capped.

The contract is stated in
[`css-parser.warrant`](../../../specs/css-parser.warrant).

The byte and token limits are defaults (2 MiB, 262144 tokens).
`try_create_css_parser_with_options` takes a `CssParserOptions` to change them,
at about 1.6 KB of peak memory per token. The nesting limit is fixed.

## Weakness classes

The CWE classes this package declares, each attacked by a `cwe_<id>_` test, are
listed in [`css-parser.hardening.json`](../../../specs/css-parser.hardening.json).
