# Changelog

## [Unreleased]

- Migrated test suite (`tests/test_fenwick_tree.lua`, `BUILD`, `BUILD_windows`) off `busted` onto `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `Harness.run_main` with TAP v14 output).

## 0.1.0 - 2026-07-14

- Add a pure-Lua Fenwick tree with linear-time construction, prefix/range/point
  queries, point updates, order-statistic lookup, and validation.
