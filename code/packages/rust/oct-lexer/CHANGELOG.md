# Changelog — `coding-adventures-oct-lexer`

## Unreleased

- Add `try_tokenize_oct`, which returns the lexical error instead of panicking; `tokenize_oct` now delegates to it and keeps its documented panic (found by the LP-4a hostile-input sweep, issue #21873).
- Add `tests/hostile_input.rs` (issue #21873, LP-4a): truncation at every prefix, delete/duplicate each token, unterminated delimiters, spliced hostile bytes, 1e5-deep bracket nesting and a 1e5 flat operator chain, built with the new `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic or stack overflow. Lexer-only: no depth-exceeded signal exists at this layer.

## 0.1.0 — 2026-05-20 (OCT02 phase 1)

Initial Rust port of the Oct lexer.  Thin wrapper around the
grammar-driven `GrammarLexer` over the embedded `oct.tokens` grammar.
First step of OCT02 — bringing Oct's frontend into Rust so the LANG VM
AOT chain can compile `.oct` files in V2 phases (3 + 4).

The Python `oct-lexer` package continues to exist for the Intel-8008
simulator backend and other Python consumers.

### Tests

5 unit tests covering:

- Simple function tokenization (`fn main() { let x: u8 = 5; }`).
- `KEYWORD` token type-name promotion (so the grammar's `"fn"` /
  `"let"` literal rules match by type name).
- 8008 intrinsic tokens (`out`, `in`, `carry`, …).
- Arithmetic and relop tokens (`+`, `-`, `==`).
- Loop / break keyword tokens.
