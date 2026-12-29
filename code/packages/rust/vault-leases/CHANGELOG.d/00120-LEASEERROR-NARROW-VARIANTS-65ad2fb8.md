- `LeaseError` — narrow variants:
  `NotFound` / `Expired` / `Revoked` / `InvalidParameter` /
  `Crypto`. `NotFound` is uniform for never-issued and
  already-reaped IDs (no existence oracle).
