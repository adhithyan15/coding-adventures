# Always execute Kiln tests

- Added `-count=1` to the complete test command in `BUILD`, `BUILD_windows`,
  and `BUILD_mac`. Coverage, the Mac timeout and verbose output, and the full
  cross-platform test suite are preserved.
- This prevents stale Go test-result cache hits when tests read repository
  fixtures outside the module; compilation caching remains enabled.
