- `LeaseInfo` — read-only metadata view (`id`, `issued_at_ms`,
  `expires_at_ms`, `read_count`, `revoked`). Deliberately does
  *not* carry the payload — callers opt explicitly into
  `read()` / `consume()` to obtain it.
