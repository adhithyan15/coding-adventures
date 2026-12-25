# Changelog

## Unreleased - Nib port I/O built-ins (#22963)

- The reference interpreter implements NIB00 N18: the three port built-ins, `nib.E29-port-selector` (`RefusalId::ALL` has 29 entries), and the port event log through the new `run_with_ports` and `PortEvent`, in the loop-back environment. The log is capped at `MAX_PORT_EVENTS`; past it the run is `OutOfFuel`.
- Tests: `tests/ports.rs`.

## 0.2.0

- NIB00 0.3.0: owner decisions 14a and 14b of N17 are implemented.
- 14a: built-ins `lo(u8) -> u4`, `hi(u8) -> u4`, `widen(u4) -> u8`,
  `digit(bcd) -> u4`; arity E07, argument type E08, literal range E01, name
  clashes E11 (fn/const/static), E12 (local), E09 (as a value); not call-graph
  edges; evaluated in the interpreter without a call frame.
- 14b: `nib.E28-mixed-precedence` (`RefusalId::E28MixedPrecedence`, `ALL` now has
  28 entries); decided by a linear scan of the expression arena before typing.
- Tests: new `tests/n17.rs` (25 tests); the catalogue, precedence and Example 2
  tests moved to the normative form; the worst-case nesting unit in
  `tests/hostile.rs` was respelled so it does not mix levels 5, 6 and 7.
- The `N17-14A` / `N17-14B` markers now point at implemented code.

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
- N17 14a and 14b were not implemented in this version (see 0.2.0).
