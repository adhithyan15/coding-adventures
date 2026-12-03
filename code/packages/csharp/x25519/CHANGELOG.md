# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port test suite off external xUnit / NuGet packages onto the zero-dependency `csharp/test-bootstrap` Level 0 TAP v14 harness (`PORT-CS-09`).

## 0.1.0

- Add a pure C# X25519 implementation from RFC 7748.
- Support base-point public-key derivation and shared-secret computation.
- Validate key lengths and reject low-order all-zero results.
- Add RFC scalar, key-agreement, masking, and iterated-vector tests.
