## [Unreleased] - the boot check and probe read `HOCOUTCR` (#24266)

- Changed: a user-trimmed HOCO, or an AGT0 in use on a divided count source,
  refuses the boot. `uno-r4-clock-probe` reports `HOCOUTCR` on a second line.
