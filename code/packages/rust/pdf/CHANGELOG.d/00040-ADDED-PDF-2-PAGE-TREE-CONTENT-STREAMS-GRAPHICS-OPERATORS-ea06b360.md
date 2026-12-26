### Added — PDF-2: page tree, content streams, graphics operators

- `Document` / `Page` build the catalogue → `Pages` → `Page` tree, reserving
  the `Pages` object first because the links run both ways: the node lists its
  kids and every page names its parent.
- `Content` writes the operators: `q`/`Q`/`cm`/`w`, `rg`/`g`/`k` fill and
  stroke colour, `m`/`l`/`c`/`re`/`h` paths painted with `S`/`f`/`B`/`n`, `W`
  clipping, and `BT`/`ET`/`Tf`/`Td`/`Tm`/`TL`/`T*`/`Tj`/`TJ` text.
- `StandardFont` covers the base-14 faces, which need no embedding. They also
  cannot render Tamil, Devanagari or CJK — that is what PDF-3 is for.

