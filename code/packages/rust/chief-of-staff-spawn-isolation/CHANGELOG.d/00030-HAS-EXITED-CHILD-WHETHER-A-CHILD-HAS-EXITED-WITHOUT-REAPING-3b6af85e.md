- `has_exited(&Child)`: whether a child has exited, without reaping it
  (`waitid(WNOWAIT)` on Unix), so `kill_session` can run while the pid is
  still the child's. `kill_session` now documents that a descendant which
  called `setsid` or `setpgid` itself survives it.

### Added

