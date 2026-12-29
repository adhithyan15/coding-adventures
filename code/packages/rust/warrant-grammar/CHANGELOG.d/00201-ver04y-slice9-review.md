### Added (VER04y slice 9 review, #21625)

- `Evaluator::with_machine_limits`: a `machine` document checked under raised limits is run under
  the same ones. The default is unchanged.
- A unit test for the W0816 guard of `abs` against a specification bit with no source, which only a
  hand-built machine reaches (source text gets W0301 first).
