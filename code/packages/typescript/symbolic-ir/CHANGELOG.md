# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Converted Starlark `BUILD` to shell `BUILD`, updated `BUILD_windows` and `package-lock.json` to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.

## [0.2.0] - 2026-05-16

### Added

- Added first-class reciprocal hyperbolic head symbols `COTH`, `SECH`, and
  `CSCH` for `Coth`, `Sech`, and `Csch`.
- Added eight Phase 27 named ODE solution function head symbols: `LEGENDRE_P`,
  `LEGENDRE_Q`, `BESSEL_J`, `BESSEL_Y`, `HERMITE_H`, `HERMITE_H2`,
  `CHEBYSHEV_T`, and `CHEBYSHEV_U`, covering the four classical
  variable-coefficient ODE families (Legendre, Bessel, Hermite, Chebyshev).

## [0.1.0] - 2026-05-08

### Added

- Initial pure TypeScript symbolic IR.
- Six immutable node forms: symbol, integer, rational, float, string, apply.
- Exact `bigint` rational normalization.
- Structural equality, structural keys, display strings, and standard CAS head symbols.
