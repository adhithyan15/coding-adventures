# Changelog

## Unreleased - 2026-08-26

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).
- Add a generated native consumer for all 18 language-neutral Scytale fixture cases.
- Pin CR02 Unicode-scalar, combining-sequence, ragged-grid, and literal-padding behavior.
- Reject brute-force inputs above 4096 scalars before allocating candidate output.
- Replace the legacy capability declaration with an explicit schema-v1 pure profile.

## 0.1.0 — 2026-04-03

- Initial release.
- `encrypt(text, key)` — Scytale transposition encryption.
- `decrypt(text, key)` — Scytale transposition decryption with padding removal.
- `brute_force(text)` — try all keys from 2 to len/2.
- Full test suite with 95%+ coverage.
