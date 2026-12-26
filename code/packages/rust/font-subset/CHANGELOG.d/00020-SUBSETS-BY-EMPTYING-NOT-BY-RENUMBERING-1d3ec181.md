### Subsets by emptying, not by renumbering

The obvious design compacts the glyph set and renumbers 0..N. That is smaller
and considerably more dangerous: `cmap`, `GSUB`, `GPOS`, `MATH`, composite
components and the PDF's own `CIDToGIDMap` all speak glyph ids, and any table
missed renders *plausible wrong glyphs*.

Glyph ids are preserved and unused glyphs emptied. `loca` keeps one entry per
glyph — four bytes each — while `glyf`, which is nearly all of the bulk (213 KB
of Inter's 407 KB; 108 KB of NotoSansJP's 128 KB), shrinks to what was asked
for. `cmap` is carried through unchanged and stays correct precisely because
nothing was renumbered, and `CIDToGIDMap` stays an identity map.

Composite glyphs pull in their components transitively: keeping `á` while
dropping `acute` gives a glyph that references an empty one — no error, just a
missing accent.

