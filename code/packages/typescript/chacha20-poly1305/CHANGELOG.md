# Changelog

## Unreleased

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to
  `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`).
- Updated `BUILD`, added `BUILD_windows`, updated `package-lock.json` to build
  `@coding-adventures/test-bootstrap` first, and added `.gitignore`.
- Consume the versioned SE04 cross-language fixture for byte-identical
  HChaCha20, raw XChaCha20, AEAD, and authentication-failure conformance.

## 0.2.0

- Add HChaCha20 subkey derivation from the pinned SE04 construction
- Add raw XChaCha20 with 24-byte nonces and caller-selected counters
- Add XChaCha20-Poly1305 authenticated encryption and decryption
- Verify the draft HChaCha20 and Appendix A.3.1 vectors exactly
- Add negative, invalid-length, empty-message, and multi-block coverage

## 0.1.0

- Initial implementation of ChaCha20-Poly1305 (RFC 8439)
- ChaCha20 stream cipher with 256-bit key, 96-bit nonce, 32-bit counter
- Poly1305 one-time MAC using native BigInt arithmetic
- AEAD combined authenticated encryption and decryption
- All RFC 8439 test vectors verified (Sections 2.4.2, 2.5.2, 2.8.2)
- Constant-time tag comparison for timing-attack resistance
- Input validation for key, nonce, and tag lengths
