# Changelog

## Unreleased

- Add `tests/hostile_input.rs` (issue #21873, LP-4a): truncation at every prefix, delete/duplicate each token, unterminated delimiters, spliced hostile bytes, 1e5-deep bracket nesting and a 1e5 flat operator chain, built with the new `hostile-input-mutations` dev-dependency. Pass = `Ok` or `Err`, never a panic or stack overflow. Lexer-only: no depth-exceeded signal exists at this layer.

- Add `try_tokenize_nib`, which returns the lexical error instead of
  panicking (NIB00 N15: a lexical error is `nib.E26-syntax`, never a panic).
  `tokenize_nib` is unchanged and now delegates to it (#21481).

- Reconcile the committed compiled token table with the canonical
  `grammar-tools generate-rust-compiled-grammars nib` output so CI can protect
  the artifact with a byte-for-byte regeneration check.
- Add `SHL` (`<<`) and `SHR` (`>>`) tokens ahead of comparison tokens so Nib
  source can express logical shifts without token splitting.

## 0.2.1 — 2026-06-13 (LANG-FULL N1)

- `src/_grammar.rs` regenerated after `nib.tokens` doc updates (the `STAR`/`SLASH`
  tokens are now multiplicative operators, not reserved-for-v2). Token definitions
  are unchanged; only embedded `line_number` metadata shifted.

## 0.2.0 — 2026-05-20 (NIB04 step 3)

- `while` added to the keyword set so `while_stmt` parses as a
  control-flow statement rather than an identifier.

## 0.1.0

- Initial Rust port of the Nib lexer with compiled grammar support.
