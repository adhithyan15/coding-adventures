- 21 unit tests covering: issue+lookup, zero-TTL rejection,
  TTL-above-max rejection, renew-extra-above-max rejection,
  multi-read counter increment, NotFound for unknown IDs,
  atomic consume + double-consume → Revoked, revoke makes read
  fail, idempotent revoke, NotFound for revoking unknown ID,
  renew extends expiry, renew-revoked → Revoked, zero-extra
  rejected, expire_due reaps both old and revoked rows,
  hex round-trip, hex parser strictness, 256 distinct IDs (no
  collision), payload Clone independence, Send+Sync compile-time
  check, and the three "natural-expiry" paths (read / renew /
  consume after wall-clock expiry).

### Security hardening (pre-merge review)

