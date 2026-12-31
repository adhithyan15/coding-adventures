## Unreleased — request policy

### Added

- `Server::bind_with_policy` and `Server::set_connection_policy`, for strict
  framing, a head check, request and write deadlines and a per-peer cap.
