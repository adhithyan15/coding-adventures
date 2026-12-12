# Changelog — caesar-cipher (Java)

## [Unreleased]

### Changed

- Migrated test suite from JUnit 5 to `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`) emitting TAP v14 offline with no external test repositories.

### Fixed

- SEC-010: `decrypt` negated the raw shift (Java `int`). `decrypt` now reduces the shift to 0..25 before negating it. `-Integer.MIN_VALUE` wraps back to `Integer.MIN_VALUE`, so the undo shifted by +2 instead of -2 and returned wrong plaintext. Tests: `decrypt` at the minimum shift against a by-hand value, plus `decrypt(encrypt(t, s), s) == t` for s in {min, min+1, -1, 0, 25, 26, max}. `encrypt` was already safe (`shift % 26 + 26` cannot overflow).

## [0.1.0] — 2026-04-25

### Added
- Initial implementation of the Caesar shift cipher.
- `encrypt(text, shift)` — shifts letters forward by `shift` mod 26; negative shifts work; non-alpha unchanged; case preserved.
- `decrypt(text, shift)` — shifts backward; delegates to `encrypt(text, -shift)`.
- `rot13(text)` — Caesar with shift=13; self-inverse.
- `bruteForce(ciphertext)` — returns all 25 non-trivial (shift, plaintext) candidates as `List<BruteForceResult>`.
- `frequencyAnalysis(ciphertext)` — chi-squared attack against English letter frequencies; returns best (shift, plaintext) guess.
- `ENGLISH_FREQUENCIES` — public `double[]` of 26 letter frequencies (A–Z).
- `BruteForceResult` and `FrequencyResult` inner classes.
- Literate source with inline shift table, historical context, and security discussion.
- 26 unit tests covering: shift arithmetic (mod 26, negatives, large values), case preservation, non-alpha passthrough, ROT13 self-inverse, brute force size/content, frequency analysis on long English texts (shift=3 and shift=13).
