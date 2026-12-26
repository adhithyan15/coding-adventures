## Unreleased - 2026-12-26 - Wasm harness step budget

The Wasm runners of `op_conformance`, `nib_conformance` and `lang_matrix` run
with a 100,000,000-instruction step budget (LANG110 SM18). A looping program
now fails with a typed `Limit::StepBudget` error instead of hanging, and in
`lang_matrix` and `op_conformance` it can never count as an expected trap.

