# Changelog

## Unreleased

### Changed

- Ported test suite from `busted` to `coding_adventures.test_bootstrap` (`Harness.Suite` / `Expect.expect`, TAP v14).

## 0.1.0

- Added the initial note-to-frequency package.
- Added note parsing for natural notes plus single sharps and flats.
- Added equal-tempered frequency mapping anchored at `A4 = 440 Hz`.
- Added tests that lock down the shared parity vectors across language ports.
