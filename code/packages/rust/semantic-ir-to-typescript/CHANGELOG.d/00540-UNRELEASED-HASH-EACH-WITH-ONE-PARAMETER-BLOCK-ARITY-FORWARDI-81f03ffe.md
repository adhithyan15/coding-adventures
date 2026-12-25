## Unreleased — Hash#each with one-parameter block arity forwarding (#18798)

- `Expr::MakeClosure` emits the closure's parameter count as `new __Sir.Closure(..., arity)` so the runtime can yield `[key, value]` pairs to 1-param blocks.

