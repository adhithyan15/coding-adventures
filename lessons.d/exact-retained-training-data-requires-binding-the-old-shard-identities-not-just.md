---
category: Testing & coverage
---

# Exact retained training data requires binding the old shard identities, not just seed and count

The layout-repair loader initially checked the old generation seed, regenerated
every retained row and compared retained row counts. Review found that a
different valid subset from the same seed could satisfy those checks while
claiming exact retention of previous TRAIN. Before launch, bind every retained
filename/metadata/payload to the pinned prior manifest and forbid replacing
retained shard names or moving old rows into new shards.

The negative control now builds a count-preserving valid alternative old-seed
row set, recomputes its gzip size/hash/metadata and still requires rejection.
This tests source membership, rather than only malformed hashes or wrong counts.
The same review caught a second read of the prior manifest: capture its bytes
once, verify them against the current manifest and pass those exact bytes into
the previous loader. Recheck captured authorities throughout publication.
