### Changed — test the order of shards that share a rank

- `doc-shard.test.ts` now writes three shards at one rank in both orders and
  asserts one listing and one render in each direction (#24243). The renderer
  already ordered by full file name, so no source changed.

