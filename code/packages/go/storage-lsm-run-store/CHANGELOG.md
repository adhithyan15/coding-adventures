# Changelog

## Unreleased

- Add an injected, bounded temporary ordered-run store with explicit ownership
  outcomes, verified reads, exact-ID cleanup retries, and no filesystem policy.
- Add explicit writer abort that closes without a footer and preserves a
  known-owned unsealed run for exact cleanup.

- Expose read-only remaining-attempt and per-run reservation snapshots so a
  serialized multi-pass scheduler can preflight its plan and live byte budget.
- Add `OpenWithReceipt` so failed reader admission preserves one attempted
  handle-close result while legacy `Open` keeps returning the primary error.
