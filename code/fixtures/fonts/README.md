# Shared font fixtures

The Rust font-subset, glyph-parser and PDF tests read these files without
depending on the human-languages curriculum. The Noto files are byte-identical
copies of the curriculum fonts. The fixture license is in [OFL.txt](OFL.txt).

- Noto Sans Tamil preserves the embedded 2022 copyright of the Noto Project Authors.
- Noto Sans JP preserves the embedded 2014–2021 Adobe copyright and the reserved font name Source.

The glyph oracle uses fontTools. Run `python3 code/scripts/generate_glyph_oracle.py`
from the repository to regenerate its expected results.
