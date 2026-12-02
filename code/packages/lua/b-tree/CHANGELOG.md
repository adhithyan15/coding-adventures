# Changelog — lua/b-tree

## [Unreleased]

### Changed
- Migrated the test suite from external `busted` to the zero-dependency
  `lua/test_bootstrap` (`coding_adventures.test_bootstrap`) TAP v14 runner and
  `expect` assertions, and updated `BUILD` / `BUILD_windows` accordingly.

## [0.1.0] — 2026-04-11

### Added
- Initial implementation of `coding_adventures.b_tree` (DT11) in Lua.
- Proactive top-down splitting on insert (single-pass, no backtracking).
- Full deletion with all CLRS sub-cases (A, B1, B2, B3, C with rotate and merge).
- `search`, `insert`, `delete`, `size`, `height`, `min_key`, `max_key`.
- `inorder` and `range_query` traversal methods.
- `is_valid` for structural verification.
- Comprehensive test suite: 15 describe blocks covering all deletion cases,
  t=2/3/5, 500+ keys, reverse-order inserts, and re-inserts.
- `is_valid` checked after every mutation.
- Literate programming style with detailed comments.
