### Every `CHANGELOG.d` is now checked (CI-S20, #22916)

- `code/scripts/changelog_shard_policy.py` checks every `CHANGELOG.d` under
  `code/`: `_meta.md` is present and shards parse, and no new repeated rank,
  empty shard or monolithic package changelog appears. Today's exceptions are in
  three baselines under `code/specs/data/changelog-shards/` that may only
  shrink. Stale entries warn; `prune` removes them.
- The Go scaffold generator now creates packages with a sharded changelog.
