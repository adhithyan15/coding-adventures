- Bump the on-disk observation format to version 2. Version 1 records still
  decode -- with the window closed, and with a quarantine deadline decoded as
  `Permanent` if it was the old `u64::MAX` sentinel and `Lapsed` otherwise,
  since a bare monotonic reading cannot be placed on this run's clock.
