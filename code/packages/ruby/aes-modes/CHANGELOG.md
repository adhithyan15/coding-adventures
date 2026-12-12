# Changelog

## [Unreleased]

### Changed

- Port test suite from `minitest` / `rake` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`test/test_aes_modes.rb`) and add `BUILD_windows`.

## 0.1.0 — 2026-04-12

### Added
- Initial implementation of AES modes of operation in Ruby
- ECB (Electronic Codebook) mode with PKCS#7 padding
- CBC (Cipher Block Chaining) mode with IV and PKCS#7 padding
- CTR (Counter Mode) with 12-byte nonce and 4-byte counter
- GCM (Galois/Counter Mode) with GF(2^128) GHASH authentication
- Comprehensive tests with NIST SP 800-38A and NIST GCM specification vectors
