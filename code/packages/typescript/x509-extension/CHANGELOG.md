# Changelog

## Unreleased

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` and Node's native test runner
  (`node --test --experimental-transform-types` with
  `--experimental-test-coverage --test-coverage-lines=90`).

## 0.1.0 - 2026-09-26

- Added bounded generic Extension decoding, defensive value bytes, trusted
  private-state DER composition, and all 48 portable cases.
- Made the Windows build front use the repository's `cmd.exe`-compatible
  dependency setup commands.
