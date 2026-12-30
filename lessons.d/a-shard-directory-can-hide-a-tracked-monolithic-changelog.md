---
category: CI & GitHub Actions
---

# A shard directory can hide a tracked monolithic changelog

CI-S20 counted package monoliths only after subtracting packages with
`CHANGELOG.d`. That made an append to Go graph's tracked `CHANGELOG.md` pass
even though the package also had shards. An exact-main disposable append passed
the old production check. Check the Git merge base's exact monolith path, mode,
and blob for every current dual-format package. An inherited dual monolith may
remain only while that identity is unchanged; a new dual or changed identity
must migrate to shards. This is a tree comparison: a delete and re-add with the
same final identity is indistinguishable from no change, and a check without a
base ref cannot prove inheritance. Keep the original monolith's byte-exact
render separate from any newer shard already beside it.
