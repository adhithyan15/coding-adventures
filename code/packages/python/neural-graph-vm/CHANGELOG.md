# Changelog

## Unreleased

### Added

- Add the NN58 scalar affine training step to the Python VM with explicit parameter bindings, tape/backward instructions, finite atomic SGD updates, and strict owned JSON continuation state.
- Add independent gradient oracles, seeded property vectors, malformed-state and overflow controls, and a bounded integer Warrant model with explicit source-binding limits.

### Changed

- Port the test suite to the zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner.

### Fixed

- Declare test-bootstrap as a direct build dependency and invoke the migrated TAP suites for multi-directed-graph and neural-network with their required source paths.
