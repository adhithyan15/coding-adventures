## Unreleased

### Fixed

- Clamp Windows to the supported single-reactor mode instead of requesting
  `SO_REUSEPORT`, which the Windows TCP provider rejects. Unix sharding remains
  unchanged; Windows multi-shard support requires a future accept fan-out.

