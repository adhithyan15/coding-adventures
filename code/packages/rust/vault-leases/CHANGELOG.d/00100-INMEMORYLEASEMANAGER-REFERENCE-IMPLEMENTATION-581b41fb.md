- `InMemoryLeaseManager` — reference implementation.
  - `issue` mints a 128-bit ID, stashes the payload, sets TTL.
  - `renew` extends from *now*, never from existing expiry, so a
    sleeping consumer can't bank renewals.
  - `revoke` is idempotent; payload is dropped (and zeroized)
    immediately, but the metadata row stays so the next call sees
    `Revoked` rather than `NotFound`.
  - `read` increments `read_count`, returns a fresh
    `Zeroizing` clone of the payload.
  - `consume` is atomic read-and-revoke under a single mutex
    acquisition — the basis for response wrapping.
  - `expire_due(now_ms)` is caller-driven; the manager has no
    background timer so the crate stays a pure library.
  - `LeaseEntry` implements `Zeroize` + `Drop` so reaped rows are
    scrubbed from memory.
