## Summary

REPO01 1c. Three Rust crates and the glyph-oracle generator stop reading the human-languages curriculum's `_fonts/`, which is leaving this repository:
- `rust/glyph-parser`
- `rust/font-subset`
- `rust/pdf`
- `code/scripts/generate_glyph_oracle.py`

The two Noto test fonts and their OFL licence are copied byte for byte to `code/fixtures/fonts/`, so the glyph oracle's digests are unchanged; only its two `FONT` path lines differ.

The three crates' changelogs are sharded first, byte-exact and in their own commit, as CLAUDE.md rule 12 requires.

Evidence, with `code/learning/human-languages/_fonts` moved out of the checkout:
- glyph-parser: 11 of 11 tests pass;
- font-subset: 10 of 10 pass, against fontTools 4.69.1;
- pdf: 55 of 55 pass, with qpdf.

doc-shard: 948 of 948.

Stacked on the REPO01 1a PR; deliver after it merges.

🤖 Generated with [Claude Code](https://claude.com/claude-code)

https://claude.ai/code/session_01AFQKxb1oUEULoQcWY6Ee4b
