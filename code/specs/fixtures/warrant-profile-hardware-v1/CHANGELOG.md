# Changelog

## Unreleased

- VER04w slice 2 (#20810): add the corpus for the `profile hardware` header and
  its lane gate: W0808, W0810 and W0811 cases, the reserved-name cases, the W0202
  stub for the `Bits` type, and `lane-refusal.warrant`.
- VER04w slice 2 review round: every refusal fixture with a non-empty span now pins it
  with a second line `-- span: <text>`; add `neg-w0001-width-hex`,
  `neg-w0001-width-suffixed`, `neg-w0202-width-leading-zeros` (`Bits<004>` is width 4),
  `neg-w0810-reserved-error-type` and `neg-w0810-reserved-error-case`.
