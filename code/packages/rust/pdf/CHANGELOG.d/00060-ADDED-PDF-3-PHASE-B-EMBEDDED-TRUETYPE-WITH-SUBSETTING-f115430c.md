### Added — PDF-3 Phase B: embedded TrueType with subsetting

`EmbeddedFont` writes the object graph a reader needs for a script the base-14
faces cannot draw: a `/Type0` font with `Identity-H` encoding, a
`/CIDFontType2` descendant carrying `/W` and an identity `CIDToGIDMap`, a
`/FontDescriptor` with `/FontFile2`, and a `/ToUnicode` CMap.
`Content::show_glyphs` writes glyph ids as two-byte codes, which is what
`Identity-H` means — passing a string would draw whatever glyphs sat at those
code points.

Widths are scaled into PDF's 1000-per-em text space and taken from the same
`font-parser` metrics the font itself reports, so the two cannot drift; a
disagreement there draws correct glyphs in the wrong places, which reads as bad
kerning rather than a bug.

