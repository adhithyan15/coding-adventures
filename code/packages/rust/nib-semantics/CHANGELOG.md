# Changelog

## 0.1.1

- Stack safety: the checker's expression typing and the interpreter's
  expression evaluation are iterative (explicit work stacks); the parser's
  precedence handling no longer recurses per level; statement handling is split
  into small functions. Worst case at the documented limits now needs about 400
  KiB of debug-build stack (was 2.6 MiB).
- `call` refuses a function whose call chain is deeper than 2 edges and a
  `Value` out of range for its type (`BadCall`); `TypedProgram` records each
  function's longest call path.
- NIB00 0.2.3: comments refuse every C0 control except tab (including a CR not
  followed by LF), DEL, U+0085, U+2028 and U+2029; `(g());` with a void `g` is
  E23.
- `check_bytes` tests the size limit before UTF-8 validation.
- Tests: Fable's worst-case chain at maximum nesting on a 1 MiB stack, dead
  deep chain through `call`, kernel sample now includes `+%` and `|`.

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
