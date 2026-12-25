# Changelog

## Unreleased - Nib port I/O built-ins (#22963)

- The frozen Route A compiler IR has no ports: the NIB00 N18 built-ins are refused with `target.route-a.no-ports` rather than compiled to a call of a function that does not exist.

## Unreleased

- **NIB00 N17 (#21520): the conversion built-ins are inlined, not called.**  The shared type checker accepts `lo`, `hi`, `widen` and `digit`, and `emit_call_expr` used to emit `Call _fn_<name>` to a function that does not exist (a silent empty CIL method on CLR, a late "Unknown symbol" / "missing function signature" / "Missing callable label" elsewhere).  Now `widen` and `digit` are a register copy, `lo` is `LOAD_IMM 15` + `AND`, and `hi`, which needs a right shift this IR does not have, is refused with `built-in `hi` (NIB00 N17) needs a shift, which this IR does not have` (N12 lets a target refuse).  `digit` of a bcd value produced by `+`/`+?` inherits #21473.  New unit tests: no call to a built-in label, the `AND 15` mask, the `hi` refusal, an unchecked wrong-arity tree.

- Tests (#21481): test programs without a `main` gained one (NIB00 N11: `nib.E20-no-main`), and the `while` backstop test lowers the unchecked tree after asserting the checker refuses it as `nib.E25-not-in-v1`.

- Tests: a `for` bound that does not fit its loop type and `+%` on `bcd` are
  now refused by the type checker (`nib.E01-literal-range`, `nib.E03-operator-type`)
  before the IR compiler runs; the tests assert the checker's refusal.
- Compile `if` / `else`, `for lo..hi` (end bound evaluated once, 0/1 loop test,
  empty and reversed ranges run zero times), `&` and `&&` (IR `AND`). `return`
  now emits `RET`, so an early return from inside an `if` or `for` leaves the
  function. Blocks are scoped: their variables' registers are reused. A literal
  `for` bound that does not fit the loop type is an error. `while`, `|`, `^`,
  `||`, `!`, `~`, `+?`, `*` and shifts remain `CompileError`s.

- Compile comparisons (`== != < <= > >=`), `-`, chained `+` / `+%` / `-` and
  parenthesised sub-expressions. Every operand that is still needed now owns a
  register (`2 +% 3` no longer computes `3 + 3`); temporaries live above the
  variables and are released per statement; running out of registers (v12) is a
  `CompileError`. `<=` / `>=` are `!(a > b)` / `!(a < b)`. A nested expression
  containing a literal is no longer mistaken for that literal. `true` / `false`
  are literals. Unknown assignment targets are an error. `if`, `for`, `&`,
  `&&`, `||`, `!`, `~`, `+?`, `*`, `|`, `^` and shifts remain `CompileError`s.

- `+%` now wraps at the width of its operand type: `u4` masks with 15, `u8` and
  `bcd` with 255. It was masked with 15 for every type, so `200 +% 100` was 12
  instead of 44. The compiler tracks variable, parameter and return types itself
  (the checker's `TypedAst::types` is keyed by node address and breaks when the
  AST is cloned); two bare literals take the type of the surrounding `let`,
  assignment or `return`.
- The right-hand operand of `+` is evaluated in R12, not the non-existent R34.

- Fail closed: `if`, `for`, `&`, comparisons, `-`, `+?`, `!`/`~`, `*`/shifts,
  chained `+`, and unresolvable names used to be silently dropped (the program
  compiled to IR that did something else). They are now a `CompileError`.
  Added `try_compile_nib` returning `Result`; `compile_nib` panics with the same
  message instead of dropping. Implementing these constructs is deliberately
  not part of this change.

- Initial Rust port of the Nib IR compiler.
- Added function labels, parameter register setup, returns, function calls, and
  wrapping-add masking so the Rust Nib-to-Wasm orchestrator can execute useful
  exported functions through the Wasm runtime.
