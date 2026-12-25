- Tests: `off_reactor_mailbox_write_wakes_the_reactor_immediately` (a 30 s poll
  timeout proves the wake fires — a dropped wake fails the test, not just slows it)
  and `concurrent_off_reactor_wakes_do_not_corrupt_the_reactor` (8 threads hammer
  the wake while clients echo). Both pass under ThreadSanitizer.

## [0.1.6] - 2026-06-14

### Added

