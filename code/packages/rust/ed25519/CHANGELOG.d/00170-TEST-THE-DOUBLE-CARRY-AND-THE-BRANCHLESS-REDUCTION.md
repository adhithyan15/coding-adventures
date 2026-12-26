## Unreleased — tests for field reduction

### Added

- A test for the value that needs both carry passes in field reduction.
- A source check that field reduction and its mask select contain no branch.
  It does not see branches the compiler might introduce.
