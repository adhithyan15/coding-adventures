# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `minitest` / `simplecov` / `rake` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`test/run_tests.rb`).

## [0.1.0] - 2026-03-22

### Added
- `Message` class with immutable design, binary wire format, factory methods
- `Channel` class with append-only log, binary persistence, crash recovery
- `Actor` class with mailbox, behavior lambdas, state management
- `ActorSystem` with lifecycle management, message delivery, dead letters
- Comprehensive test suite with 58 test cases targeting 80%+ coverage
