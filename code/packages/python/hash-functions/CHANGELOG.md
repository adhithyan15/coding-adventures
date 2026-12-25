# Changelog

## Unreleased

### Changed
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

### Fixed
- Align the documented FNV-1a and MurmurHash3 vectors with the tested
  algorithms and corrected DT17 contract, including the exact 64-bit `abc`
  example. Hash behavior is unchanged.
- Recreate the package virtual environment on every BUILD invocation, pin
  Python 3.13, and run lint, formatting, type checking, and tests through that
  named environment on Unix and Windows.
- Require strict MyPy on both BUILD fronts and keep the complete recipes pinned
  by the repository regression.

## 0.1.0 — 2026-04-08

Initial release.

### Added
- `fnv1a_32`: FNV-1a 32-bit hash with module-level `FNV32_OFFSET_BASIS` and `FNV32_PRIME` constants
- `fnv1a_64`: FNV-1a 64-bit hash with module-level `FNV64_OFFSET_BASIS` and `FNV64_PRIME` constants
- `djb2`: Dan Bernstein's shift-and-add hash (64-bit output, no truncation)
- `polynomial_rolling`: Polynomial rolling hash over configurable base and Mersenne prime modulus
- `murmur3_32`: MurmurHash3 32-bit with seed parameter, implementing full 4-byte block loop, tail handler, and fmix32 finalizer
- `avalanche_score`: Measures fraction of output bits changed per input bit flip
- `distribution_test`: Chi-squared uniformity test across buckets
- All functions accept `bytes | str` (str UTF-8 encoded automatically)
- Literate comments explaining the bit-level mathematics of each algorithm
- 95%+ test coverage with known-answer vectors from official test suites
