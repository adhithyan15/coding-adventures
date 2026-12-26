## [0.2.0] — the queue only delivers

### Changed

- Now durable publish/subscribe (DQ02 revision 2): subscriptions, fenced
  leases, latest-wins, one message per compact key, expiry, attempts with
  backoff, dead letters. Record version 2; version 1 logs are refused.

### Removed

- The effect code (`begin_effect`, `settle`, `resolve`), moved to
  `effect-ledger`.
