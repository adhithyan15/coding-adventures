## Unreleased: a BVM22 specification edit selects board-vm-ir

- `code/specs/BVM22-static-capability-tables.md` is now a declared repository
  input of `rust/board-vm-ir`. The crate's feature-registry tests read the
  specification's tables, so a specification-only change must run them and
  must change the package's cache hash; before, neither happened.
- The path is in the exact-routing and predicate-coverage tests.
