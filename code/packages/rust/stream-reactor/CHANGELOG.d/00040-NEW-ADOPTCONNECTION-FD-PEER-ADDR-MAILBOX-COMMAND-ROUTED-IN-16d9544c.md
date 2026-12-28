- New `AdoptConnection { fd, peer_addr }` mailbox command, routed in
  `drain_mailbox` (it mints a fresh `ConnectionId`, so it bypasses the
  `ConnectionId`-keyed dispatch path).

### Changed

