### Changed

- `Mutant` and `Sabotaged<B>` moved from the test support into the library as
  `warrant_bitblast::sabotage`, generic over any `Backend`: the discharge of VER04y 7.4 runs the
  same mutants the differential tests run. No behaviour change.
