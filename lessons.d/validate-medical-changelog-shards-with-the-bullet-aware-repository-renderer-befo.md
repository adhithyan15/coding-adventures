---
category: Testing & coverage
---

# Validate medical changelog shards with the bullet-aware repository renderer before release

The extracted storage PR passed its Python tests but its new medical changelog
shard started with a level-three heading. This document uses top-level bullets;
the repo-wide metadata job rejected the shard before running later contracts.
The curriculum extraction repeated the same authoring mistake. Convert only the
new entries to the existing bullet format, and invoke the repository doc-shard
reader on each changed shard set before release. Python tests and a whitespace
check do not validate Markdown partition structure. Preserve historical shard
bytes and do not relax the renderer or its inventory.
