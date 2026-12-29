## [Unreleased] - the boot check refuses a HOCO trim and a divided AGT0 (#24266)

- Changed: `HOCOUTCR` must be 00h (RA4M1 hardware manual §8.2.23 p.152:
  required while HOCO clocks USB); the measurement cannot see a trim.
- Changed: `boot_timer::take` returns `None`, writing nothing, for an AGT0 in
  use on a divided count source, whose cycle is longer than the waits.
  `BootClockProbe::start_timer` returns whether it got the timer.
- Changed: the clock report is two lines, the second carrying `HOCOUTCR`
  (`report_lines`).
