## [Unreleased] — linear token patterns

### Added

- `tests/test_linear_tokens.py` reads the repository's `.tokens` files and
  times each once-quadratic pattern on its witness input, so a grammar that
  regresses fails even when a generated copy has not been rebuilt.

