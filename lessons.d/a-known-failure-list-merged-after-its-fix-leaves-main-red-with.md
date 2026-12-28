---
category: Testing & coverage
---

# A known-failure list merged after its fix leaves main red with stale rows

A "known failures, only shrinks" list is written against the code its branch
saw. The toy-gallery list named ten GIF failures; the GIF fix merged a few hours
before the list did, both pull requests were green on their own, and main then
failed on ten stale rows. Before merging such a list, merge current main and run
the check again. When fixing a listed bug, search for the list and delete the
rows in the same change, and keep a negative control so the check can still be
shown to fail once the list is empty.
