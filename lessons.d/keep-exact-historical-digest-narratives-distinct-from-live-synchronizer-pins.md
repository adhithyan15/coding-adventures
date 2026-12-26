---
category: Supply chain & CI pinning
---

# Keep exact historical digest narratives distinct from live synchronizer pins

After D21l's origin/order corrections, sync-boundary safely refused the previous
current digest in two native build-tool changelog paragraphs. Those exact
paragraphs recorded the earlier reviewed D21 main integration; they were not
live code/test/projection pins. The guard was correct to refuse an unknown use
and wrote no projections. Do not treat the independent Node fixture pass as
validating that blocked boundary or change old history into new results.

Log a separate bounded infrastructure item (#22052). Preserve historical bytes
and teach the scanner only the exact complete block at each exact known path,
requiring one occurrence. Continue scanning all remaining text, with negatives
for changed/duplicated/relocated blocks and additional boundary/registry pins.
Never add a broad markdown exclusion, abbreviate a digest to evade detection
or weaken stale-pin checks. Review the precise change before resuming sync.
