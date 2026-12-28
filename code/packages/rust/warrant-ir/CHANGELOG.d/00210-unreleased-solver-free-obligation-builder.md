Added `Prover::build_expected_equivalence_obligation` to reconstruct the
canonical mismatch DIMACS without invoking the SAT solver or DRAT checker. The
retained-artifact producer now shares the same CFG admission, symbolic execution,
and miter construction path.
