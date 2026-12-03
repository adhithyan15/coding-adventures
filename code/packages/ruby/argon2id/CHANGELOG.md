# Changelog — coding_adventures_argon2id

## [Unreleased]

### Changed

- Port test suite from `minitest` / `rake` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`test/test_argon2id.rb`) and add `BUILD_windows`.

## 0.1.0 — 2026-04-20

### Added
- Initial implementation of Argon2id (RFC 9106) for Ruby.
- `Argon2id.argon2id` / `Argon2id.argon2id_hex` — binary tag or hex string.
- Keyword options: `key`, `associated_data`, `version`.
- Implements Argon2 v1.3 (0x13) only.
- RFC 9106 §5.3 gold-standard vector plus 18 parameter-edge tests (19 total).
