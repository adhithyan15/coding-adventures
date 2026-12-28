- Replaced the `StreamReactorOptions::connection_id_seed` shared `AtomicU64` with
  `shard_index` / `shard_bits` fields. Uniqueness across shards no longer needs a
  cross-shard atomic on the accept hot path — the shard bits plus each reactor's
  private sequence are unique by construction.

### Added

