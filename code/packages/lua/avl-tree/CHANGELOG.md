# Changelog

## Unreleased

- Migrated the test suite from external `busted` to the zero-dependency
  `lua/test_bootstrap` (`coding_adventures.test_bootstrap`) TAP v14 runner and
  `expect` assertions, and updated `BUILD` / `BUILD_windows` accordingly.

## 0.1.0 - 2026-07-14

- Add a pure-Lua persistent AVL tree with rotations, balanced deletion, lookup,
  order statistics, custom comparison, and structural validation.
