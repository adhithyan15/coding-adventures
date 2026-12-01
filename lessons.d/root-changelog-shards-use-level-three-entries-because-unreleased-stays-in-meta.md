---
category: CI & GitHub Actions
---

# Root changelog shards use level-three entries because Unreleased stays in _meta

The root `CHANGELOG.md` keeps its `## [Unreleased]` banner in
`CHANGELOG.d/_meta.md`; each entry shard starts at level three (`###`). A
level-two section shard fails the repository-wide `check:doc-shards` run even
when its filename and body are otherwise valid. Use the actual document's
`DOC_SHARD_PLANS` level and derive the shard filename from the full heading.
