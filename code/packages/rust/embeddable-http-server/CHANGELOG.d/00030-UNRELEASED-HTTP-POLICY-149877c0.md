## Unreleased — request policy

### Added

- `HttpPolicy` (`bind_with_policy`, `HttpConnectionState::with_policy`):
  strict framing against request smuggling, a head check that refuses a
  request before its body is sent, replaceable error replies, `100 Continue`,
  and one request per connection. The default is the previous behaviour.
- `set_connection_policy` (deadlines and per-peer cap, from `tcp-runtime`) and
  a public `serialize_response` for the replies it sends.

### Fixed

- Statuses 401, 403, 405, 408, 409, 415, 422, 426, 429, 431, 503 and 505
  were sent with the reason phrase "OK".
