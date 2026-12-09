---
category: Compiler / VM / language pipeline
---

# Java CharSequence append takes an exclusive end index

### The failure

`StringBuilder.append(CharSequence, start, end)` takes an exclusive end offset,
not a start plus length. Passing a relative fragment length as the third
argument can throw for text at a nonzero source offset or silently append the
wrong range when the coordinates happen to fit.

### The fix

Compute the fragment's bounded end once, then use `(start, end)` consistently
for both raw copying and entity-scanned slices. Exercise short raw text after
nonzero prefixes to catch coordinate confusion.
