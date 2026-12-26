# Shared test fonts

Font files that tests in more than one package read. They live here, outside
any one package or curriculum, so a package's tests never depend on another
project's files being checked out.

| File | Licence | Read by |
|---|---|---|
| `Inter-Regular.ttf` | SIL OFL 1.1 (notice and licence embedded in the font) | `rust/glyph-parser` (oracle), `code/scripts/generate_glyph_oracle.py` |
| `NotoSansTamil-Static.ttf` | SIL OFL 1.1 (`OFL.txt`) | `rust/glyph-parser`, `rust/font-subset`, `rust/pdf`, `code/scripts/generate_glyph_oracle.py` |
| `NotoSansJP-Subset.ttf` | SIL OFL 1.1 (`OFL.txt`) | the same |

Each font's copyright notice, as its own `name` table gives it (ID 0):

- `Inter-Regular.ttf`: Copyright 2016 The Inter Project Authors.
- `NotoSansTamil-Static.ttf`: Copyright 2022 The Noto Project Authors
  (https://github.com/notofonts/tamil).
- `NotoSansJP-Subset.ttf`: (c) 2014-2021 Adobe (http://www.adobe.com/), with
  Reserved Font Name 'Source'. Subsetting dropped this font's embedded licence
  entry (ID 13), so `OFL.txt` is its only licence text.

`OFL.txt` is kept byte-identical to the curriculum's copy. Its header names
other Noto fonts (Arabic and Nastaliq) rather than these two; the licence
terms are the same SIL OFL 1.1, and the notices above are the ones that
apply to the files here.

The two Noto fonts were copied here byte for byte from the human-languages
curriculum's `_fonts/` (REPO01 1c), which keeps its own copies for the books.
Keep the bytes identical when updating either copy: the glyph parser's
`oracle.txt` digests are computed from these exact files, so any change to a
font is a change to the oracle and must regenerate it with
`code/scripts/generate_glyph_oracle.py`.

`OFL.txt` is the SIL Open Font License text shipped with the Noto fonts.
