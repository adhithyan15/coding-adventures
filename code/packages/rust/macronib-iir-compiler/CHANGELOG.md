# Changelog

## Unreleased

- Test (#21481): the eight-backend identity row used `FACTOR * 7`; NIB00 v1 refuses `*` (`nib.E25-not-in-v1`), so it is now `FACTOR + 7`, the same shape of expansion.

## 0.1.0

- Compose MacroNib with the generic preprocessor and Nib's existing frontend.
- Check primary and included source against byte and token budgets before
  lexer allocation, including an aggregate cap across nested includes; bound
  all supplied in-memory includes before copying them.
- Add `.include`, object-like `.set`, and `.ifdef`/`.else`/`.endif` handling.
- Verify direct IIR identity against hand-expanded Nib source, including an
  eight-backend matrix row.
