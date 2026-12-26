# Shared test fonts

Font files that tests in more than one package read. They live here, outside
any one package or curriculum, so a package's tests never depend on another
project's files being checked out.

| File | Licence | Read by |
|---|---|---|
| `Inter-Regular.ttf` | SIL OFL 1.1 | `rust/glyph-parser` (oracle), `code/scripts/generate_glyph_oracle.py` |
| `NotoSansTamil-Static.ttf` | SIL OFL 1.1 (`OFL.txt`) | `rust/glyph-parser`, `rust/font-subset`, `rust/pdf`, `code/scripts/generate_glyph_oracle.py` |
| `NotoSansJP-Subset.ttf` | SIL OFL 1.1 (`OFL.txt`) | the same |

The two Noto fonts were copied here byte for byte from the human-languages
curriculum's `_fonts/` (REPO01 1c), which keeps its own copies for the books.
Keep the bytes identical when updating either copy: the glyph parser's
`oracle.txt` digests are computed from these exact files, so any change to a
font is a change to the oracle and must regenerate it with
`code/scripts/generate_glyph_oracle.py`.

`OFL.txt` is the SIL Open Font License text shipped with the Noto fonts.
