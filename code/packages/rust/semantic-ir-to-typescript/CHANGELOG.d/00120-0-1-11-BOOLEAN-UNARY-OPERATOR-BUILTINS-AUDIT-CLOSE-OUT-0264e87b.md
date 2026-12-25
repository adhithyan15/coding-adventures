## 0.1.11 — boolean/unary operator builtins (audit close-out)

Builtin-coverage audit of what the Ruby frontend emits as a `BuiltinCall`
reaching this backend.  Ruby `&&`/`and`, `||`/`or`, `!`/`not`, and unary minus
lower to `BuiltinCall("and"/"or"/"not"/"neg", …)` — previously they fell
through to the eager `callBuiltin` dispatch and threw at runtime.  Now native:

- `and`/`or` → the same truthy-guarded short-circuiting arrow IIFE as
  `Expr::LogicalAnd`/`LogicalOr` (Ruby short-circuit + SIR truthiness).
- `not` → `(!__Sir.truthy(x))`; `neg` → `(-(x))`.
- Remaining audit-found builtins (`range`, `splat`, `double_splat`,
  `block_pass`, `yield`, `lambda`, `defined?`) are call-ABI / control-flow
  shaped and tracked as a follow-up; until then they hit core's now-descriptive
  unknown-builtin error rather than a cryptic failure.

New direct-SIR tests for `and`/`or`/`not`/`neg` native lowering.

