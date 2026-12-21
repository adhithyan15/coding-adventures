# Changelog

## Unreleased

### Changed

- Ported the test suite (26 tests, unchanged) off `pytest` / `pytest-cov` onto the
  zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_mnewton.py`;
  the shared `raises` / `approx` / `register_namespace` helpers come from `coding_adventures_test_bootstrap`). Dropped the
  pytest dev dependencies and `[tool.pytest.ini_options]`.

## 0.1.0 — 2026-04-27

Initial release.

**Newton's method numeric root finder for the MACSYMA symbolic VM.**

- `mnewton_solve(f_ir, x_sym, x0_ir, eval_fn, diff_fn, tol, max_iter)` — pure
  algorithm that iterates Newton's method symbolically/numerically. Derivative
  is computed once via `diff_fn` (symbolic) then evaluated on each step via
  `eval_fn` + `cas-substitution.subst`.
- `MNewtonError` — raised when the derivative is zero at the current iterate
  (flat tangent — Newton step undefined).
- `mnewton_handler(vm, expr)` — VM handler for `MNewton(f, x, x0)` and
  `MNewton(f, x, x0, tol)` IR applies. Returns `IRFloat(root)` on convergence,
  unevaluated on failure.
- `build_mnewton_handler_table()` — returns the `{"MNewton": mnewton_handler}`
  dict for wiring into `SymbolicBackend`.
- 22 tests covering: linear/quadratic/cubic convergence, multiple starting
  points, exact-root detection, non-numeric x0, zero-derivative guard,
  custom tolerance, sin(x) near π, wrong-arity inputs.
