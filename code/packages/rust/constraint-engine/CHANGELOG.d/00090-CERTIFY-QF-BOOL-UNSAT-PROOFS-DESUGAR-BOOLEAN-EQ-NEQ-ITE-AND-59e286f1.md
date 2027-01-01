### Certify QF_Bool UNSAT proofs, desugar Boolean Eq/NEq/Ite, and fix LIA cancellation (VER39)

- Added `UnsatCertificate` and `Engine::check_sat_certified` / `SatTactic::solve_certified` / `BvTactic::solve_certified`, exposing `drat-check`-verified DIMACS CNF and DRAT proofs for both `QF_Bool` and `QF_BV`.
- `SatTactic` now desugars Boolean `Eq`, `NEq`, and `Ite`, and `Engine` sort-checks `QF_Bool` assertions before solving and rejects conflicting duplicate `declare_var` sorts.
- `LiaTactic` interval propagation now detects 0-variable cancelling linear contradictions such as `(= x (+ x 1))` directly as `Unsat`.
