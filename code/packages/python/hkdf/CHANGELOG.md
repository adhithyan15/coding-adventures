# Changelog

All notable changes to this package will be documented in this file.

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_hkdf.py`).

## [0.1.0] - 2026-04-12

### Added

- HKDF-Extract: concentrate entropy from IKM into a pseudorandom key using HMAC
- HKDF-Expand: derive output keying material from PRK using chained HMAC blocks
- Combined HKDF (extract-then-expand) convenience function
- SHA-256 and SHA-512 support
- Empty salt handling (uses HashLen zero bytes per RFC 5869)
- All three RFC 5869 Appendix A test vectors (SHA-256)
- Edge case tests for boundary lengths, error conditions, and domain separation
- Literate programming style with extensive inline documentation
