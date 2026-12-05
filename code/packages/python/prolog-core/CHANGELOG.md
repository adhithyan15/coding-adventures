# Changelog

## Unreleased

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_prolog_core.py`).
- Add ISO/Core operator defaults for strict term equality, variant equality,
  and standard term ordering (`==/2`, `\\==/2`, `=@=/2`, `\\=@=/2`, `@</2`,
  `@=</2`, `@>/2`, and `@>=/2`).
- Add SWI CLP(FD) operator defaults for `#=/2`, `#\=/2`, `#</2`, `#=</2`,
  `#>/2`, `#>=/2`, `in/2`, `ins/2`, and `../2`.

## 0.1.0

- Added shared Prolog operator-table and directive IR primitives
- Added default ISO/Core and SWI-Prolog operator tables
- Added shared `op/3` directive interpretation helpers for file-scoped operator updates
- Added shared DCG expansion helpers for grammar rules and `phrase/2` / `phrase/3`
- Added shared module/import metadata helpers for `module/2` and `use_module/1,2`
- Added shared `term_expansion/2` and `goal_expansion/2` metadata helpers
