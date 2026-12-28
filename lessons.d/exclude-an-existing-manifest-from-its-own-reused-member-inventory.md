---
category: Testing & coverage
---

# Exclude an existing manifest from its own reused member inventory

A repeated source-line report correctly regenerated counters but inventoried the previous manifest already in its output directory. Writing the new manifest then invalidated that self-entry. The raw native/profile/source data were unaffected.

Exclude manifest.json explicitly when building member inventories, even when the first run started in an empty directory. Preserve prior reports and executed producer bytes, regenerate only the reporting metadata with a separately identified finalizer, and verify every final member hash afterward. Do not rerun measurements or silently relabel historical producers to repair a metadata-only retention error.
