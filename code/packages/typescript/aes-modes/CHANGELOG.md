# Changelog

## [Unreleased]

### Changed

- Migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`) to `@coding-adventures/test-bootstrap` + native Node test runner (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via `tsconfig.test.json` (`dist-test/`).
- Added `build` script, conditional `exports` in `package.json`, `BUILD_windows`, `.gitignore`, and regenerated `package-lock.json` with zero Vitest/Vite dependencies.
- Annotated `Uint8Array` variables in `ghash`, `gcmEncrypt`, and `gcmDecrypt` for strict TypeScript compilation.

## 0.1.0 — 2026-04-12

### Added
- ECB mode encryption/decryption (INSECURE — educational only)
- CBC mode encryption/decryption with PKCS#7 padding
- CTR mode encryption/decryption (stream cipher, no padding)
- GCM mode authenticated encryption/decryption with GHASH
- PKCS#7 padding and unpadding utilities
- GF(2^128) multiplication for GHASH
- Comprehensive tests using NIST SP 800-38A and GCM test vectors
- Literate programming style with educational explanations
