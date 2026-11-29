---
category: Testing & coverage
---

# A comparison-rule grid must exempt only the newly registered boundary classes

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
---
category: Testing & coverage
---

# A comparison-rule grid must exempt only the newly registered boundary classes

When an intentionally amended comparator is tested against its previous behavior on a grid, keep
the old-rule assertion for every pair except the exact new tolerance classes. A broad expected
change can hide an accidental widening, while an unmodified grid can pin a rule that the spec has
explicitly replaced. Add separate synthetic positive and negative controls for every tolerance.
