## Unreleased — exact escaping, refused characters, checked path data

### Fixed

Found by the REPO01 1b property and fuzz tests, each checked against an
independent strict XML 1.0 parser:

- A NUL, another forbidden C0 control character, a lone surrogate, or
  U+FFFE/U+FFFF in any caller string was written into the SVG, which made
  the document malformed. Such a value is now refused with a `RangeError`
  naming the field and code point.
- A `glyph_id` of 0, a surrogate or U+FFFE passed the range check and was
  written as a character reference XML forbids. Only XML characters are
  written now; anything else becomes U+FFFD.
- Tab, newline and carriage return in an attribute, and carriage return in
  text, were written literally, so a parser read back spaces or newlines
  instead. They are now character references, so every caller string
  round-trips exactly.
- Path coordinates skipped the finite-number check, so `NaN` and `Infinity`
  reached the `d` attribute. An unknown command kind was written as
  `undefined`. Both are refused now.
- The negative-dimensions refusal now starts `PaintVM SVG:` like every other.

### Verified

- `tests/properties.test.ts`:
  - 3,000 typed scenes render well-formed or are refused deliberately, with
    output bounded by input size;
  - 3,000 corrupted scenes never yield malformed output;
  - 3,000 caller strings round-trip exactly;
  - nesting past the VM's limit, and a self-containing scene, are refused.
- All 1,181 committed book figures still render byte-identically
  (`human-language-data` `check:figures`, with a one-byte negative control).
- 116 tests; 100% lines, 99.03% branches (was 90.76%).

