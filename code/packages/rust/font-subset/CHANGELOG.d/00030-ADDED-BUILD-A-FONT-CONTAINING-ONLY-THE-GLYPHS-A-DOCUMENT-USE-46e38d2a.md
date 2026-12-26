### Added — build a font containing only the glyphs a document uses

`subset(&FontFile, &BTreeSet<u16>) -> Subset`, producing a valid TrueType file
ready to embed as a PDF `FontFile2`.

A CJK font is several megabytes and a study sheet uses a few hundred glyphs, so
embedding the whole face turns a two-page export into a 20 MB file. Engram is a
language-study app, so this is the normal case rather than an edge case.

