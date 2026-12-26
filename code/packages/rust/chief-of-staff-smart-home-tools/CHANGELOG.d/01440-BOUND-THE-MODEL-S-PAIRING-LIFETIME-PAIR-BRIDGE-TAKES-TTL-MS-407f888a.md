- Bound the model's pairing lifetime: `pair_bridge` takes `ttl_ms` (at most
  `MAX_PAIRING_TTL_MS`, ten minutes) in place of `expires_at_ms`, and the
  expiry is computed from the trusted invocation clock. `pair_bridge` and
  `complete_pairing` return `credential_bound` instead of `vault_ref`.
