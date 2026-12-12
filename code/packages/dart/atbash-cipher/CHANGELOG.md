# Changelog

## [Unreleased]

### Changed

- Migrate test suite off `package:test` onto `coding_adventures_test_bootstrap`
  (`dart run test/atbash_cipher_test.dart` and
  `dart run test/generated_classical_cipher_fixture_test.dart`).

### Added

- Execute all six normative `classical-ciphers-v1` Atbash objects in generated,
  dependency-free native tests pinned to the corpus digest and case roster.

## 0.1.0 - 2026-08-26

### Added

- Add the CR01 ASCII Atbash encrypt/decrypt API.
- Cover complete alphabets, case, punctuation, Unicode pass-through, empty
  input, and involution behavior.
- Add strict cross-platform build gates and an empty authority profile.
