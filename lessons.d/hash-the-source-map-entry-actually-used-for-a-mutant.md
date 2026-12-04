---
category: Testing & coverage
---

# Hash the source-map entry actually used for a mutant

The paired Java source-control manifest queried its `PayloadCodec.java` source
maps with a basename, but the map keys were repository-relative package paths.
Both lookups returned `null`, so the recorded pair hash described no source.
Use and assert the exact relative key before hashing the before/after source
digests.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
