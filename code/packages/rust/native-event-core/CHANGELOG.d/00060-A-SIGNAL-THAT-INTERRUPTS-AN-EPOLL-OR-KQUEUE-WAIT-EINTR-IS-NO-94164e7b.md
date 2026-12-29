- A signal that interrupts an epoll or kqueue wait (EINTR) is no longer a
  `poll` error, which ended `tcp-reactor`'s `serve`. An infinite wait is made
  again; a bounded wait ends early with no events, so it never runs longer
  than asked and needs no clock.

## [0.1.0] - 2026-04-17

### Added

