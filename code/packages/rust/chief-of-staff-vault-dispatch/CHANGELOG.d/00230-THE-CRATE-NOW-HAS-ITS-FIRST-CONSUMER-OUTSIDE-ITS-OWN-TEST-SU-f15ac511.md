- The crate now has its first consumer outside its own test suite: the
  `weather-agent-e2e` end-to-end harness. That is a CI exercise, not a
  deployment -- see the note on the daemon below. It registers
  through the bridge instead of its own `vault.request_lease` handler, which had
  drifted in two ways that mattered: it accepted any TTL the lease layer would
  take (ninety days, versus the bridge's fifteen-minute agent ceiling) and built
  its error with `format!`, which V2 forbids.
