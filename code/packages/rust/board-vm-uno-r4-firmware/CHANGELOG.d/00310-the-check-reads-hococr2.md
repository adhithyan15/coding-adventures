## [Unreleased] - the boot clock check and probe read `HOCOCR2` (#24266)

- Fixed: the boot clock check now reads `HOCOCR2`, the HOCO frequency in
  force, and `uno-r4-clock-probe` reports it.
