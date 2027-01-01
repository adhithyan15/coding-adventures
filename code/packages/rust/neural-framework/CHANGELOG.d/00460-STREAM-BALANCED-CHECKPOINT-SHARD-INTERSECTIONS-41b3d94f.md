### Stream balanced checkpoint shard intersections

- Plan balanced u64 coordinate intervals and stream nonempty source-to-destination
  intersections with both local offsets. Exact integer arithmetic and constant
  metadata handle large extents and skip empty ranks directly.
