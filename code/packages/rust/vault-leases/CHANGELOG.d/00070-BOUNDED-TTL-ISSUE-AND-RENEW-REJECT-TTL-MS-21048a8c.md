- **Bounded TTL**: `issue` and `renew` reject `ttl_ms` /
  `extra_ms` greater than `MAX_TTL_MS = 90 days`. The previous
  `saturating_add` would have pinned a lease to effectively
  infinite expiry on a `u64::MAX` input, growing the in-memory
  table without bound. Replaced with `checked_add` + the
  upper-bound check.
