- `binds_vaults` no longer trips clippy 1.100's `needless_bool` in the test
  build (an early `return false` followed by `true`): one expression per cfg arm,
  same behaviour.

### Added

