# Changelog

## [Unreleased]

### Changed

- Port test suite from external `package:test` onto internal
  `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14),
  eliminating external `package:test` dependency.
- Update `BUILD`, `BUILD_windows`, `README.md`, and `.gitignore` to run
  `dart pub get --offline`, `dart format --output=none --set-exit-if-changed lib test`,
  `dart analyze --fatal-infos`, `dart run test/trie_test.dart`, and
  `coverage:test_with_coverage --test=test/trie_test.dart`.

## 0.1.0 - 2026-08-26

### Added

- Add the generic DT13 trie with exact lookup, explicit nullable-value
  presence, ordered prefix enumeration, longest-prefix matching, deletion
  pruning, and invariant validation.
- Define Unicode-scalar traversal and scalar-numeric ordering without implicit
  normalization or locale collation.
- Keep every operation stack-safe for long keys and redact keys and values from
  the structural string representation.
- Add strict cross-platform build gates, 90% minimum coverage, and an empty
  authority profile.
