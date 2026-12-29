## [Unreleased] - the boot check refuses a LOCO trim (#24266)

- Changed: `LOCOUTCR` must be 00h (RA4M1 hardware manual §8.2.21 p.151).
  LOCO is the reference the frequency is measured against, and its accuracy
  figure is the untrimmed one. The clock report's second line carries it.
