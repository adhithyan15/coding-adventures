## Unreleased — the Noto fixtures are read from code/fixtures/fonts

- `tests/fixtures/oracle.txt` names `code/fixtures/fonts/NotoSansTamil-Static.ttf`
  and `code/fixtures/fonts/NotoSansJP-Subset.ttf` instead of the
  human-languages curriculum's `_fonts/` copies (REPO01 1c). The fonts were
  copied byte for byte, so every digest in the oracle is unchanged; only the
  two `FONT` path lines differ. The tests pass with the curriculum's
  `_fonts/` absent. `code/scripts/generate_glyph_oracle.py` reads the same
  paths.

