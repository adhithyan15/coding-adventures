# Changelog

## Unreleased

- Add `EncodeSlot` for the exact 52-byte portable frame and zero commit marker.
  `Program` uses the same payload encoder before applying a cut.
- Add bounded field-grid and direct fuzz checks for bytes, refusal order, zero
  results, and value ownership.
- Add a deterministic isolated-page publication and inspection profile for
  portable FTL mapping records, including a terminal-byte commit marker.
- Add `InspectEnvelope` to classify page programming and commit state before
  record decoding. Keep `Inspect` as the mapping-record decoder over committed
  envelope bytes.
