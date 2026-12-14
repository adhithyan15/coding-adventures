# Changelog

## 0.1.0

- New crate: an independent reference interpreter for Nib implementing NIB00
  0.2.2 (N1 to N16, refusal catalogue E01 to E27) with no dependencies.
- `check` / `check_bytes`: hand-written lexer and parser, the N1 literal-typing
  algorithm, id precedence, scopes, call graph (E15 before E16), documented E27
  limits.
- `run` / `call`: typed values, wrapping, saturation and `bcd` decimal wrap,
  shifts by the width or more give 0, short-circuit and left-to-right
  evaluation, scoped loop variables, the `(r, S)` observable and fuel.
- Not implemented on purpose: N17 14a (conversion built-ins) and 14b (E28).
