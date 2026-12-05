---
category: CI & GitHub Actions
---

# Root CHANGELOG shards must start at the root plan heading level

The repository `CHANGELOG.md` is sharded with heading level 3. A new root
`CHANGELOG.d/*.md` entry that starts with a level-1 `#` heading makes
`npm run check:doc-shards --silent` fail even when its filename and prose are
valid. Match the root changelog's `DOC_SHARD_PLANS` heading level (`###`) and
keep document-level preamble in `CHANGELOG.d/_meta.md`. Run the document-shard
check before relying on metadata CI.
