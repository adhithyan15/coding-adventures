- `issue` now sweeps revoked and expired entries before applying the cap.
  `expire_due` is caller-driven and a repo-wide search finds no call site
  outside this crate, so without an inline sweep a table full of long-dead
  entries would deny service on the strength of leases nobody can use. The cap
  therefore means "outstanding", not "ever issued".

## [0.2.0] - 2026-08-09

### Added

