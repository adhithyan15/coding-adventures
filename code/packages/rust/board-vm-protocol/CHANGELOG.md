# Changelog

## Unreleased — panic hook removed from the evidence harness (CI-S16)

- `tests/generated/warrant_evidence.rs` no longer installs the silent
  `std::panic::set_hook` from the shared evidence prelude (issue
  #21974). Both BUILD fronts now run the monkey-patch policy scoped
  to this package, and its CI-S16 allowlist entry is deleted.
  Verdicts and TAP output are unchanged.

## Unreleased

- Generated Warrant harnesses now fail with status 1 when a requested manifest cannot be written, after the complete TAP report is flushed.
- Canonicalize the temporary parent used by the fresh CRC evidence controller
  so the path-guarded manifest writer works with macOS system temp paths. Keep
  the fresh-file, regular-file, and exact-HEAD-byte checks unchanged.
- Add an independently generated, language-neutral BVM01 protocol corpus for
  CRC, frame/COBS/ULEB, every scalar and variable-length payload API, tagged
  values with independent typed-field expectations, exact truncation errors,
  and selected malformed boundaries.
- Consume the corpus from the Rust protocol tests and check its Python reference
  in the package build.
- Add the first source-bound VER adopter for the public CRC-16 function, with an
  independent 256-byte singleton table, known-answer examples, a separate
  model-only lemma, generated evidence, and bounded mutation controls. Its scope
  is limited to those named inputs and does not cover the package or arbitrary
  byte strings.
- Reject zero bytes inside COBS data spans; add the shared malformed-frame vector and retain canonical 254/508-byte full-run encoding.
