### Added — checked Pomsky P0b CPU literal profile

Added direct target-independent literal/sequence IR lowering with original source
spans, explicit whole/start/search scope and independent frontend/VM budgets.
Compilation always uses the checked VM boundary; foreign policies do not change
SafeX snippet checks. Added typed refusals, selected-span/Boolean queries, 148
official compiler output fixtures plus five supplementary observations, independent
model/Rust regex parity and owned lowering/admission/storage/IR fault controls.

Parity exposed pinned per-literal CR codegen behavior, including consecutive CR
and adjacent-literal boundaries. Preserved that foreign behavior without changing
syntax-only values, comment handling, the VM or SafeX language. No full Pomsky,
SIMD/GPU, performance or usage-coverage claim is introduced.

- Requalified the unchanged P0b package after its final syntax parent merged.
  The guarded parent-first squash restack preserves the exact own patch; complete
  BUILD/formatting/Clippy/policy checks pass on pinned merged main, with explicit
  historical coverage, held-profile and G-1 analysis limitations.
