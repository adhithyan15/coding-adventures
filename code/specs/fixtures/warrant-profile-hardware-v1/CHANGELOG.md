# Changelog

## Unreleased

- VER04w slice 4 (#20810): add `pos-worked-values.warrant`, every worked value of
  VER04w 5.1 as an `example` (47 of them); `tests/bits_eval.rs` runs them in the
  evaluator and every one must be true.

- VER04w slice 3 (#20810): the checker types `Bits<N>`, so the four `neg-w0202-*`
  documents are now `pos-bits-type-*` (accepted). Add one positive and one negative
  document per row of VER04w 3.5, every refusal of section 6 with its message, the
  narrowing and cap cases, the nibble ALU of 3.1, and an optional `-- message: <text>`
  header line.

- VER04w slice 2 (#20810): add the corpus for the `profile hardware` header and
  its lane gate: W0808, W0810 and W0811 cases, the reserved-name cases, the W0202
  stub for the `Bits` type, and `lane-refusal.warrant`.
- VER04w slice 2 review round: every refusal fixture with a non-empty span now pins it
  with a second line `-- span: <text>`; add `neg-w0001-width-hex`,
  `neg-w0001-width-suffixed`, `neg-w0202-width-leading-zeros` (`Bits<004>` is width 4),
  `neg-w0810-reserved-error-type` and `neg-w0810-reserved-error-case`.
