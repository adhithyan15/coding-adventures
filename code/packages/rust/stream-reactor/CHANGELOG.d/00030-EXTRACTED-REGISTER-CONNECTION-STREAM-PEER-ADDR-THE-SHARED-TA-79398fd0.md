- Extracted `register_connection(stream, peer_addr)` — the shared tail that
  configures a stream, sets readable interest, mints the shard-encoded
  `ConnectionId`, and builds per-connection state — so `accept_ready` and the new
  adopt path produce identical connection state. No behavior change for accept.

### Tested

