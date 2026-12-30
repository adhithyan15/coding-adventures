- **`net.fetch` enforces a total deadline** (D18V V-R5; #22149). Only each
  read and write was bounded, so a server sending one byte every 14 s could
  hold a call, and the host's data-plane thread, almost indefinitely. One
  deadline now covers connect, TLS handshake, request write and the whole
  response read: before every socket call the timeout is set to
  `min(per-operation, remaining)`, and a spent deadline is `timeout`. It is
  `NET_FETCH_TIMEOUT_SECONDS` (45), the same constant the tool declares as
  `timeout_seconds`. A deadline spent during DNS redeems no lease. A TLS
  handshake timeout now reports `timeout`, not `tls`. **Breaking:**
  `NetFetch::new` and `NetFetch::production` take an
  `Arc<dyn MonotonicClock>` (the crate ships no clock), `Transport::exchange`
  takes a `&Deadline`, and `Limits` has `total_timeout`.
