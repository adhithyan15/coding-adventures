# Changelog

## [Unreleased]

- Migrated test suite (`tests/test_hash_functions.lua`, `BUILD`, `BUILD_windows`) off `busted` onto `coding_adventures.test_bootstrap` (`Harness.Suite`, `Expect.expect`, `Harness.run_main` with TAP v14 output).

## 0.1.0 - 2026-07-16

- Add pure Lua FNV-1a 32/64, DJB2, polynomial rolling, and MurmurHash3 hashes.
- Add deterministic avalanche and bucket-distribution analysis helpers.
- Preserve binary input and exact 64-bit bit patterns without dependencies.
