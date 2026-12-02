# Changelog

## Unreleased

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=80`).
- Run POSIX dependency lock commands explicitly through Bash on Windows.

## [0.5.0] — 2026-05-29

- Track M2 — port the MACSYMA `load("name")` runtime package directive
  from Python (committed in `dc78e0931`).  Surface contract:
  - `load("orthopoly")` flips a per-session gate on `MacsymaBackend`
    that turns on the closed-form orthogonal polynomial evaluators.
  - Until then, `legendre_p(3, x)`, `chebyshev_t(4, x)`, `hermite(2, x)`,
    and friends round-trip unevaluated, matching the Python runtime.
  - After `load("orthopoly")`:
    - `legendre_p(n, x)` reduces via the Bonnet recurrence.
    - `chebyshev_t(n, x)`, `chebyshev_u(n, x)` reduce via the standard
      two-term recurrence.
    - `hermite(n, x)` reduces via the physicists' two-term recurrence
      (Maxima's convention: `H_0 = 1`, `H_1 = 2x`).
    - `legendre_q`, `bessel_j`, `bessel_y` are passthrough — symbol is
      "known" but no closed form is applied.
  - Non-integer / negative `n` keeps the expression unevaluated.
  - `load("nonexistent")`, `load("../etc/passwd")`, `load("os")`, etc.,
    raise `MacsymaUserError` with a clear message that advertises the
    available packages.
  - Loading is idempotent and per-session (two backends stay
    independent).
- Security note: the load handler dispatches via a compile-time-constant
  `LOAD_ALLOWLIST` and a static `switch` arm.  There is no `eval`,
  `Function()`, dynamic `import()`, or path lookup; a hostile name
  string can never be turned into an executable code path.
- New surface names: `load`, `legendre_p`, `legendre_q`, `chebyshev_t`,
  `chebyshev_u`, `hermite`, `bessel_j`, `bessel_y` in
  `MACSYMA_NAME_TABLE`.
- New exports: `LOAD`, `MacsymaUserError`, plus a `loadedPackages`
  field on `MacsymaBackend`.

## [0.4.0] — 2026-05-29

- Feed the TypeScript MACSYMA session assumption context into direct
  `abs`, `sqrt`, and `log` evaluation, matching Python reference behavior
  for cases such as `assume(x >= 0); sqrt(x^2)`, `log(x^3)`, and `abs(x)`.

## [0.3.0] — 2026-05-14

- Add TypeScript MACSYMA parity for EllipticE (second kind) integration:
  - `integrate(sqrt(1-k^2*sin(theta)^2), theta, 0, %pi/2)` → `EllipticE(k)`
  - `integrate(sqrt(1-k^2*sin(theta)^2), theta)` → `EllipticE(theta, k)`
- Add TypeScript MACSYMA parity for EllipticPi (third kind) integration:
  - `integrate(1/((1+n*sin(theta)^2)*sqrt(1-k^2*sin(theta)^2)), theta, 0, %pi/2)` → `EllipticPi(n, k)`
- Fix numeric modulus extraction: `(1/2)^2` now correctly yields modulus `1/2`
  for EllipticE/Pi recognition (same fix as `symbolic-vm` v0.3.1).
- Add pipeline tests for numeric modulus forms (k=1/2, n=2, k=1/2).

## [0.2.0] — 2026-05-14

- Add TypeScript MACSYMA parity for elliptic first-kind integration, so
  `integrate(1/sqrt(1-k^2*sin(theta)^2), theta)` returns
  `EllipticF(theta, k)` and the `[0, %pi/2]` definite form returns
  `EllipticK(k)`.
- Add TypeScript MACSYMA parity for perfect-cube expansions, so
  `factor(x^3 + 3*x^2*y + 3*x*y^2 + y^3)` returns `(x+y)^3` and
  `factor(x^3 - 3*x^2*y + 3*x*y^2 - y^3)` returns `(x-y)^3` through the
  shared symbolic VM handler.
- Delegate `factor` to the canonical TypeScript symbolic VM handler so common
  multivariate terms such as `factor(x^2*y - y)` reduce through the shared CAS
  substrate.
- Add TypeScript MACSYMA parity for shared integer content in multivariate
  common-factor expressions, so `factor(2*x*y + 2*x*z)` returns `2*x*(y+z)`.
- Add TypeScript MACSYMA parity for the bivariate perfect-square factoring
  foothold, so `factor(x^2 + 2*x*y + y^2)` returns `(x+y)^2`.
- Add TypeScript MACSYMA parity for the bivariate difference-of-squares
  factoring foothold, so `factor(x^2 - y^2)` returns `(x-y)*(x+y)`.
- Add TypeScript MACSYMA parity for bivariate cubic identities, so
  `factor(x^3 - y^3)` and `factor(x^3 + y^3)` return the textbook two-factor
  decompositions through the shared symbolic VM handler.
- Add TypeScript MACSYMA parity for four-term bilinear grouping, so
  `factor(x*y + x*z + y + z)` returns `(x+1)*(y+z)` through the shared
  symbolic VM handler.
- Add `?` / `? topic` help-query handling for TypeScript MACSYMA sessions and
  JSON responses.
- Wire `assume`, `forget`, `is`, `declare`, `properties`, and `propvars` to a
  TypeScript MACSYMA session assumption context so declared properties feed
  property queries and assumption-backed relation checks.
- Route `ev(expr, display2d)` JSON and browser display text through the
  TypeScript `cas-pretty-printer` 2D MACSYMA box renderer while preserving the
  symbolic IR result for history and downstream evaluation.
- Wire `TrigReduce` runtime dispatch to the TypeScript `cas-trig` package.
- Wire `Simplify`, `RatSimplify`, `TrigSimplify`, and `TrigExpand` runtime
  heads to the TypeScript `cas-simplify` and `cas-trig` packages.
- Wire `Subst(value, variable, expr)` to the TypeScript `cas-substitution`
  structural substitution package.
- Wire deterministic MACSYMA list heads (`Length`, `First`, `Rest`, `Last`,
  `Append`, `Reverse`, `Range`, `Map`, `Apply`, `Sort`, `Part`, `Flatten`,
  and `Join`) to the TypeScript `cas-list-operations` package.
- Wire direct `Solve(f(linear) = constant, var)` transcendental equations to
  the TypeScript `cas-solve` `trySolveTranscendental` handler, returning
  `List(...)` symbolic inverse and periodic-family solutions.
- Wire `Solve(inequality, var)` to the TypeScript `cas-solve`
  `trySolveInequality` handler for polynomial inequalities, returning
  `List(...)` interval predicates and preserving unevaluated fallback behavior.
- Wire `Solve(List(...), List(...))` / `linsolve` to the TypeScript
  `cas-solve` exact linear-system solver, returning `List(Rule(var, value))`
  for square systems and preserving unevaluated fallback behavior.

## 0.1.0

- Add pure TypeScript MACSYMA runtime sessions, history lookup, display
  metadata, constants, and JSON result helpers.
