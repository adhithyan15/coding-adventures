## Unreleased — sim/beam keeps its failure kinds apart (2026-12-26, LANG110)

- A frontend panic, a raised trap and a platform fault are different results in
  `nib_conformance`. A panic agrees only with a `stage frontend` crash, a trap
  only with a `stage beam-run` crash, and a fault with nothing.
- The BEAM differential also checks trailing labels before `int_code_end`, CR LF
  in `trim` and `split`, and the corners of `lists:sublist/3`.
