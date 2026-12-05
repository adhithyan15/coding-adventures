# Changelog

All notable changes to the SHA-512 Lua package will be documented in this file.

## [0.1.1] - Unreleased

- Consume the bounded HF04 corpus and encode both halves of SHA-512's length field.
- Ported test suite from `busted` to `coding_adventures.test_bootstrap` (`Harness.Suite` / `Expect.expect`, TAP v14).

## [0.1.0] - 2026-04-05

### Added
- Initial implementation of SHA-512 (FIPS 180-4)
- `hex(message)` function returning 128-character lowercase hex string
- `digest(message)` function returning 64-element byte array
- Full FIPS 180-4 test vectors
- Literate-style inline documentation explaining the algorithm
