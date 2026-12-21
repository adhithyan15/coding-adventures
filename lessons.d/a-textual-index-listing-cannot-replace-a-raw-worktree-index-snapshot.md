---
category: CI & GitHub Actions
---

# A textual index listing cannot replace a raw worktree index snapshot

A worktree mutation can rewrite Git's index, including sparse-index extensions and
other binary metadata. Before creating a branch, merging, staging, or changing
sparse patterns, copy the raw per-worktree index and sparse-checkout file to
separate immutable evidence paths and record their byte lengths, ownership,
mode, and SHA-256 hashes. Also save plain porcelain status, refs, and a readable
`git ls-files -s` listing for semantic comparison.

The textual listing helps explain tracked path modes and blobs, but it cannot
reconstruct the original index bytes or extensions. If the raw index was missed,
record the limitation and preserve current post-mutation state as a distinct
artifact. Do not label that capture as recovery, infer that no user data was
lost, or overwrite a sealed report.
