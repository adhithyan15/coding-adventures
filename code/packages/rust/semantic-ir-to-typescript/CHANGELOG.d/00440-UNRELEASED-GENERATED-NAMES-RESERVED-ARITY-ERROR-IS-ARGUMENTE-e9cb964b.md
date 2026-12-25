## Unreleased — Generated names reserved; arity error is `ArgumentError` (issue #18466)

- **`sanitize_ident` escapes the names the emitter binds around user code**:
  `__sir…` in any case (the `__Sir*` imports, `__sir_result`, loop
  temporaries), `_a` (a closure wrapper's argument array), `__l`, `__kw`,
  `__exc`, and the globals the emitted code calls inline (`Map`, `Object`,
  `Error`).  The closure wrapper evaluates its captured values inside
  `(..._a) => …`, so a captured `_a` read the argument array.
  (`__sir_block__` keeps its spelling.)
- **A strict closure's arity error is `ArgumentError`.**  When the module
  imports the exception runtime it is raised with
  `__SirExc.raiseError("ArgumentError", …)`, so `rescue ArgumentError`
  catches it (a native `TypeError` was a plain `StandardError` to
  `rescueMatches`); otherwise nothing can catch it, and an `Error` named
  `ArgumentError` keeps the uncaught report the same without adding a
  runtime import to every program with a lambda.
- `tests/twig_generated_names.rs` runs the cross-backend table, with an
  inline stub of `sir-runtime-exceptions` beside the existing ones.

Security-review follow-up:

- `await` and `implements` are reserved words.  Every emitted file is an
  ES module in strict mode, where both are reserved.
- **Non-finite float literals** are `1e999`, `(-1e999)` and `(0 / 0)`.
  They were Rust's `{:?}` spelling — `inf` and `-inf` are not JavaScript,
  and `NaN` is a global name a user declaration could shadow.

