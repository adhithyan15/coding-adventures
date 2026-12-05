# Changelog — scytale-cipher (Java)

## Unreleased - 2026-08-26

- Port unit and generated fixture tests off JUnit 5 onto internal `java/test-bootstrap` (`Suite`, `L0Runner`, `Expect`, TAP v14) while preserving JaCoCo coverage verification.
- Add a generated native consumer for all 18 language-neutral Scytale fixture cases.
- Align grid cells and key bounds with CR02 Unicode scalar values.
- Define ragged-ciphertext decryption and remove only trailing U+0020 padding.
- Reject brute-force inputs above 4096 scalars and add a pure capability profile.

## [0.1.0] — 2026-04-25

### Added
- Initial implementation of the Scytale columnar transposition cipher.
- `encrypt(text, key)` — writes row-by-row into `key` columns with space padding, reads column-by-column.
- `decrypt(text, key)` — inverse transposition; strips trailing padding spaces.
- `bruteForce(text)` — tries keys 2 to `text.length / 2`; returns `List<BruteForceResult>`.
- Input validation: `key < 2` or `key > text.length` throws `IllegalArgumentException`.
- `BruteForceResult` inner class with `key` and `text` fields.
- Literate source with grid diagram, historical context (Spartan scytale), and security discussion.
- 22 unit tests covering: basic encryption/decryption, padding, roundtrip for multiple texts and keys, input validation, brute force.
