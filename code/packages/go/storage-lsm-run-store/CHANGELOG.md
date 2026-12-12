# Changelog

## Unreleased

- Add an injected, bounded temporary ordered-run store with explicit ownership
  outcomes, verified reads, exact-ID cleanup retries, and no filesystem policy.
- Add explicit writer abort that closes without a footer and preserves a
  known-owned unsealed run for exact cleanup.
