## Unreleased — forced inlining is release only

- `decode_next`, its byte readers and the signature lookups are inlined by
  force only without `debug_assertions`. In a debug build the forced copies
  had pushed the Uno R4's debug firmware past its flash. Release builds are
  unchanged, byte for byte.
