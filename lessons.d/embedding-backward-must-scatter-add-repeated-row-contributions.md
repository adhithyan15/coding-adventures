---
category: Python
---

# Embedding backward must scatter-add repeated row contributions

A lookup table can return the same learned row at multiple output positions.
Its reverse pass must add every position's upstream gradient into that row.
Assignment or last-write-wins loses contributions whenever a token repeats.
Use a paper oracle with duplicate indices and non-identical upstream values,
then compare the dense gradient row by row. Central finite differences provide
an independent check that does not reuse the scatter implementation.
