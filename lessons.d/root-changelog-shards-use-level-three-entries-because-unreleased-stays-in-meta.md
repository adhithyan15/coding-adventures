---
category: CI & GitHub Actions
---

# Root changelog shards use level-three entries because Unreleased stays in _meta

The root `CHANGELOG.md` keeps its `## [Unreleased]` banner in
`CHANGELOG.d/_meta.md`; each entry shard starts at level three (`###`). A
level-two section shard fails the repository-wide `check:doc-shards` run even
when its filename and body are otherwise valid. Use the actual document's
`DOC_SHARD_PLANS` level and derive the shard filename from the full heading.

PR #21166 repeated this with a level-one heading: filename-shape and local link
checks passed, but the exact-head CI document rebuilder rejected the entry.
Correct both the heading level and the filename digest (hash the complete
`### ...` line), then run the actual `npm run check:doc-shards` command before
pushing. Even a lowercase commit-hash prefix is not the heading digest; the
shard contract rejects it. Focused checks are not a substitute for the
document-plan validator.
