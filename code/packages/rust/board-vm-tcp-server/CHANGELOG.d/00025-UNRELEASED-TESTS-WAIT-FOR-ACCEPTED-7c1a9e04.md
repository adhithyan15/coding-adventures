## Unreleased — tests wait for `Accepted` instead of polling once

- `tests/owned_lifecycle.rs`: seventeen places polled once right after
  `connect` and required `ConnectionEvent::Accepted`. The server is
  non-blocking and caller-polled, so `Idle` is a correct answer while the
  kernel has not yet put the connection on the accept queue. They now use
  `poll_until_non_idle` (one-second deadline). Product code is unchanged.
  Measured on macOS: before, 100 of 100 parallel runs of the test binary
  failed; after, 100 of 100 passed.
