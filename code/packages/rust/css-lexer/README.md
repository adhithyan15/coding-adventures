# coding-adventures-css-lexer

A CSS lexer for the coding-adventures project. This crate tokenizes CSS source code using the grammar-driven lexer from the `lexer` crate.

## How it works

Instead of hand-writing tokenization rules, this crate loads the `css.tokens` grammar file and feeds it to the generic `GrammarLexer`. The grammar file defines all of CSS's tokens — identifiers, at-keywords, hash tokens, dimensions, numbers, strings, operators, and delimiters — in a declarative format.

CSS tokenization is notably more complex than JSON because of compound tokens (`10px` is one DIMENSION token, not NUMBER + IDENT), context-dependent disambiguation (`#fff` as color vs `#header` as ID — both are HASH tokens), and diverse token types (at-keywords, function tokens, URL tokens, unicode ranges).

## How it fits in the stack

```
css.tokens       (grammar file)
       |
       v
grammar-tools    (parses .tokens into TokenGrammar)
       |
       v
lexer            (GrammarLexer: tokenizes source using TokenGrammar)
       |
       v
css-lexer        (THIS CRATE: wires grammar + lexer together for CSS)
       |
       v
css-parser       (consumes tokens to build AST)
```

## Usage

```rust
use coding_adventures_css_lexer::{create_css_lexer, decode_css_escapes, try_tokenize_css};

// Quick tokenization — returns Result<Vec<Token>, LexerError>
let tokens = try_tokenize_css("body { color: red; }").expect("valid CSS");

// Escapes are kept as written; decode identifiers when comparing them
assert_eq!(decode_css_escapes(r"md\:flex"), "md:flex");

// Or get the lexer object for more control
let mut lexer = create_css_lexer("h1 { font-size: 16px; }");
let tokens = lexer.tokenize().expect("tokenization failed");
```

## Untrusted input

Stylesheets are network input, so this crate never panics on them (CWE-248).
Text that is not a CSS token, such as an unterminated string or a stray `$`, is
returned as an error. CSS escapes, non-ASCII identifiers, form feed and a
leading byte order mark are handled as described in
`code/specs/16-css-parser.md`.

## Recovering tokenizer

`try_tokenize_css_recovering_with_options` never fails on the text, as CSS
Syntax Level 3 requires: a code point no token matches is a `DELIM` token, an
unterminated string a `BAD_STRING`, a malformed unquoted `url(` a `BAD_URL`.
`css-parser`'s error recovery drops whatever holds one. Only the size limits
are errors.

## Token types

The CSS lexer produces these token categories:

- **IDENT** — identifiers like `body`, `color`, `font-size`
- **AT_KEYWORD** — at-rules like `@media`, `@import`, `@keyframes`
- **HASH** — hash tokens for colors (`#ff0000`) and IDs (`#main`)
- **STRING** — quoted strings (single or double)
- **NUMBER** — plain numbers like `0`, `3.14`
- **DIMENSION** — numbers with units like `16px`, `1.5em`, `100%`
- **PERCENTAGE** — percentage values like `50%`
- **Delimiters** — `{`, `}`, `(`, `)`, `[`, `]`, `:`, `;`, `,`
- **EOF** — end of file

## Limits and contract

`try_tokenize_css` accepts at most `MAX_CSS_SOURCE_BYTES` (2 MiB) and
`MAX_CSS_TOKENS` (262144); past either is a `LexerError`, never a truncated
list. `create_css_lexer` is the raw lexer and applies no limits.

The contract is stated in
[`css-lexer.warrant`](../../../specs/css-lexer.warrant).

Both limits are defaults. `try_tokenize_css_with_options` takes a
`CssLexerOptions` to raise or lower them; a parser needs about 1.6 KB of memory
per token at its peak.

## Weakness classes

The CWE classes this package declares, each attacked by a `cwe_<id>_` test, are
listed in [`css-lexer.hardening.json`](../../../specs/css-lexer.hardening.json).
