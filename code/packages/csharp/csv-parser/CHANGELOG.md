# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port test suite off external xUnit / NuGet packages onto the zero-dependency `csharp/test-bootstrap` Level 0 TAP v14 harness (`PORT-CS-03`).

## [0.1.0] - 2026-04-16

### Added

- Hand-rolled RFC 4180 style CSV parser with quoted-field support
- Delimiter-aware state machine handling escaped quotes and mixed newline styles
- Tests covering ragged rows, blank lines, custom delimiters, and error cases
