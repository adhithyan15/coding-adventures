### Changed — the Noto test fonts are read from code/fixtures/fonts

- `tests/embedded_font_gate.rs` reads `NotoSansTamil-Static.ttf` and
  `NotoSansJP-Subset.ttf` from `code/fixtures/fonts/`, not from the
  human-languages curriculum's `_fonts/`, which is leaving this repository
  (REPO01 1c). Same bytes, so both oracles see the same files. The tests pass
  with `_fonts/` absent. Test-only; the crate is unchanged.

