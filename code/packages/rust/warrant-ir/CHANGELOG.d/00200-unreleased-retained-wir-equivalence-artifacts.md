`Prover::prove_equivalence_with_artifact` now retains the exact DIMACS and
DRAT bytes for equivalence proofs. `verify_equivalence_artifact` requires the
expected WIR function and independently reconstructed formula, recomputes the
obligation identity, and checks the proof with `drat-check` without invoking
the SAT solver. The verifier also requires the expected miter kind. This
evidence is scoped to WIR; it does not close source
lowering fidelity or Rust source binding.

Artifact verification now admits only finite function, DIMACS, and DRAT byte
sizes before formatting or parsing; the DRAT kernel's existing variable and
work caps remain in force. Paths cut off by loop unrolling return `Unknown`;
this API certifies complete-return paths only.
