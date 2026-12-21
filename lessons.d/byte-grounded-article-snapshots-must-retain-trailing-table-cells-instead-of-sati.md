---
category: Testing & coverage
---

# Byte-grounded article snapshots must retain trailing table cells instead of satisfying prose whitespace rules

The clinical-review evidence passed byte/hash checks, then `git diff --check`
flagged trailing spaces in three original canonical article snapshots. Those
spaces followed empty table cells in the licensed upstream text. Trimming them
would change the article digests, source authority and byte-coordinate maps.

Preserve source bytes. Mark the exact immutable evidence directory `-text` to
prevent checkout normalization and narrowly disable trailing-space checks for
its original article snapshots. Keep ordinary whitespace checks on code and
documentation. The repo already uses this approach for byte-exact conformance
fixtures; do not expand the exception to maintained application source.
