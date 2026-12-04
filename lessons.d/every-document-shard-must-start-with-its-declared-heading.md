---
category: CI & GitHub Actions
---

# Every document shard must start with its declared heading

A root changelog entry contained its update text but omitted its level-three
section heading. The document shard validator rejected it because the first
section shard must begin with the heading used to split and reassemble the
source document; `_meta.md` owns the preamble. A valid filename and digest do
not make a heading-less shard valid.

When adding a changelog shard, start with the exact declared heading, derive the
slug and digest from that heading, and run the repository's `doc-shard-cli
--check CHANGELOG.md` metadata check. Do not move section text into `_meta.md` to
silence the heading error.
