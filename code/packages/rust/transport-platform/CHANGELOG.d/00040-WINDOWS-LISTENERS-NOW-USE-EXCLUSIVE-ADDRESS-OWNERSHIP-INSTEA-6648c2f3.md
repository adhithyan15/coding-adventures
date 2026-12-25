- Windows listeners now use exclusive address ownership instead of mapping the
  cross-platform `reuse_address` flag onto Winsock's unsafe TCP listener
  `SO_REUSEADDR` semantics

## [0.1.1] - 2026-06-14

### Added

