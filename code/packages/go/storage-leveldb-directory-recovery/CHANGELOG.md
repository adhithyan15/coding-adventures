# Changelog

## Unreleased

- Add all-or-zero recovery across one held LevelDB directory, its selected
  manifest, live tables, and selected WALs.
- Add detached `Discover` catalog selection with one root listing and no WAL or
  table opens before replay.
- Add `DiscoverBounded` to collect one sorted, count-bounded directory snapshot
  after manifest recovery and bind both catalogs from that snapshot.
- Classify root directory enumeration as `fs.list`, while retaining `fs.read`
  for CURRENT, manifest, and selected WAL file reads.
