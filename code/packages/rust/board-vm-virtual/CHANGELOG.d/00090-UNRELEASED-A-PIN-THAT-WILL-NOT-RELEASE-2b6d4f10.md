### Added

- Scenario statement `fault gpio <pin> release_fails [count=N|forever]`: the
  next closes of the open pin fail and leave it open, so `RESET_VM` and the
  fault-stop hook can be exercised on `sim://` (#24250).
