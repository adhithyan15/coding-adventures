### Repeated shard ranks are allowed (CI-S20 R2, #24243)

- Two `CHANGELOG.d` shards may share a rank. They are ordered by full file
  name, byte-wise. `changelog_shard_policy.py check` now warns about a repeated
  rank instead of failing; `repeated-ranks-baseline.txt` only silences the
  warning. All other rules fail as before.
- The CI-S20 spec, CLAUDE.md rule 12 and two lessons say the same.
  `journal_release.py` already ordered ties this way and now has a test.

