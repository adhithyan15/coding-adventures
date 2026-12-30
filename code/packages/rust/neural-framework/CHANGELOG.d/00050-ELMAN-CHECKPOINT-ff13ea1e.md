## Unreleased — Versioned scalar Elman checkpoint

- Encode and decode fixed-width scalar Elman state with bit-exact binary64
  parameters, a closed activation tag and a bounded committed update count.
- Read through an injected byte source and validate the whole record before
  returning a replacement.
