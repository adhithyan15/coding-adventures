## [Unreleased] — the hook check reads comments properly

### Fixed

- `tests/no_test_hooks.rs` could be passed by a comment that opened on one
  line and closed before a `cfg` on the next, or by flipping what `flawed!`
  is outside tests. Comments are now removed by a string-aware reader and the
  macro is compared whole.
