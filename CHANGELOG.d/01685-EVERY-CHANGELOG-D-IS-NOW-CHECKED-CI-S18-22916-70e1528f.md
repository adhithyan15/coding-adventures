### Every `CHANGELOG.d` is now checked (CI-S18, #22916)

- `code/scripts/changelog_shard_policy.py` checks every `CHANGELOG.d` under
  `code/`: `_meta.md` is present and shards parse, ranks are unique, and no new
  monolithic package changelog appears. Today's exceptions are in two baselines
  under `code/specs/data/changelog-shards/` that may only shrink.
