## Unreleased — connection policy

### Added

- `set_connection_policy` and a re-export of `ConnectionPolicy`.

### Fixed

- `TcpConnectionInfo::local_addr` was the listener's address, which is
  `0.0.0.0` for a wildcard bind. It is now the address the peer connected to.
