# Changelog

## Unreleased

- Add `tests/hostile_input.rs` (issue #21873, LP-4a): truncation at every prefix, delete/duplicate each token, unterminated delimiters, spliced hostile bytes, 1e5-deep bracket nesting and a 1e5 flat operator chain, built with the new `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic or stack overflow. Lexer-only: no depth-exceeded signal exists at this layer.

## 0.1.0 — 2026-10-07

- Add MacroNib directive and include-path tokens over Nib's lexical rules.
- Guard grammar parity and generated lexer table against drift.
