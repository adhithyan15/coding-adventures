## [Unreleased] - a refused boot says which field (#24266)

- Changed: `BootClockFault::Selection { field, read }` replaces the four
  register faults, and its reason names the field, the value read and the
  value expected.
- Added: `boot_timer`, which borrows AGT0 over an injected register file and
  never restarts it, and `clock_report`, the three clock registers as a line
  of text and as blinks.
