## Unreleased — the rule for retrying DNS calls lives here

- New: `MAX_CALL_SLEEP_MS` (65,535), `MAX_DNS_EXCHANGES_PER_CALL` (8) and
  `const fn dns_call_wait_is_bounded(attempts, resolvers, backoff_ms)`, the
  one definition of which `network.dns.exchange_udp_retry` and
  `network.dns.exchange_udp_fallback` calls may be made: at least one
  exchange, at most 8, and at most 65,535 ms of backoff between them in
  all. It moved here from `board-vm-runtime` so that the host's program
  writers can apply the same function without depending on the runtime.
- Test: the function against the rule in 64-bit arithmetic for every
  attempt count and backoff, with zero, one, two and 255 resolvers.
