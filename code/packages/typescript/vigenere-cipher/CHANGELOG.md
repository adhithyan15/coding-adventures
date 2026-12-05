# Changelog

## Unreleased - 2026-08-26

- Changed: migrated test runner from Vitest (`vitest`, `@vitest/coverage-v8`)
  to `@coding-adventures/test-bootstrap` + native Node test runner
  (`node --experimental-test-coverage --test-coverage-lines=80 --test`) via
  `tsconfig.test.json` (`dist-test/`), and updated
  `code/scripts/generate_vigenere_fixture_consumers.py`.
- Changed: updated `BUILD`, added `BUILD_windows`, updated `package-lock.json`
  to build `@coding-adventures/test-bootstrap` first, and added `.gitignore`.
- Execute all 26 normative Vigenere fixture objects through the generated native consumer.
- Align Vigenere transforms and cryptanalysis with CR03 ASCII, limit, ordering, 90%-threshold, tie, and exact-key-length behavior.
- Add direct native regressions for Unicode pass-through, preflight limits, and deterministic low-signal analysis.


## 0.1.0 -- 2026-04-04

### Added
- `encrypt(plaintext, key)` -- Vigenere encryption with case preservation
- `decrypt(ciphertext, key)` -- Vigenere decryption
- `findKeyLength(ciphertext, maxLength?)` -- IC-based key length estimation
- `findKey(ciphertext, keyLength)` -- Chi-squared key recovery
- `breakCipher(ciphertext)` -- Fully automatic cryptanalysis
- Comprehensive test suite with parity vectors and cryptanalysis tests
