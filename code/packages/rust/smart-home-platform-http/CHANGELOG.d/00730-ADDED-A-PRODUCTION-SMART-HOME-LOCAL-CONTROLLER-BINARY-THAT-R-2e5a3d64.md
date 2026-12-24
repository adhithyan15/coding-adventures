- Added a production `smart-home-local-controller` binary that restores the
  durable runtime store, uses a live clock, and atomically persists authorized
  desired-state and service mutations before returning success.
