### Changed

- `JobEncoder` contract (DI-P6): a failed encoder stays failed and a finished
  one stays finished. `check_dialect` now rejects dialects that do not, and a
  gate that accepts a job other than the expected pages and lines.

### Fixed

- Toy: unknown error bits were ignored, the gate never checked the expected
  line count, and a source with rows left over was cut short.
- `FaultyDialect`: an injected encoder failure now persists.

### Added

- Numbered properties DI-P1 to DI-P9 with a falsifying defect each
  (`cfg(test)` only, gated by `tests/no_test_hooks.rs`), and hostile inputs.
