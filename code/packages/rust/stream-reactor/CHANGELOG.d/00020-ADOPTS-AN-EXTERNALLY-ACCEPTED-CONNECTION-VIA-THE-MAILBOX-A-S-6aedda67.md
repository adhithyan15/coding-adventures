- `adopts_an_externally_accepted_connection_via_the_mailbox`: a separate listener
  accepts a real loopback connection, the socket is handed to the reactor via
  `adopt_connection`, and the reactor echoes it. Passes under ThreadSanitizer
  (the `OwnedFd` crosses threads through the mailbox).

## [0.1.7] - 2026-06-14

### Added

