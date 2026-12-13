---
category: Security boundaries
---

# Range ceilings must include the plain spans gaps create

A range list of size N can produce almost 2N output spans when every token is
separated by an unclassified source gap. A tokenizer range limit therefore does
not bound the emitted annotation count by the same value.

Apply a separate output-span ceiling while constructing the source tiling, and
return the stable plain-source fallback before the shared renderer's bound is
exceeded. Test dense ranges at the exact ceiling and sparse ranges that cross
the emitted-span limit. Otherwise the highlighter can claim successful output
that the renderer later discards.
