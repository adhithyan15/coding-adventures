---
category: CI & GitHub Actions
---

# GitHub tree creation needs bounded batches even when every blob was uploaded successfully

The products-site deployment after PR #20893 passed its build, browser-quality
checks and deploy-input checksum, then failed while publishing through Forme.
Run 47488055812, job 145590463018, returned GitHub HTTP 422: the request timed
out and its input was likely too large. The REST adapter submitted every tree
change in one request after creating the content blobs.

Build immutable intermediate trees with bounded entry counts and encoded JSON
bytes, using each returned tree as the next request's base. Commit and verify
only the final tree, then perform the existing single non-forced ref update.
This preserves ownership checks, stale deletions and sibling publishers while
avoiding a whole-catalog tree request. Failure abandons intermediate objects.

Exercise a catalog-scale diff against a provider stub that rejects oversized
requests, and check the final tree contents, deletions, sibling preservation
and single publication point. Byte bounds must count serialized UTF-8,
including escaped paths, separators and the base-tree envelope. Keep arbitrary
422 validation errors permanent; retries alone do not shrink an oversized
request. A live production deployment still needs to confirm provider behavior.
