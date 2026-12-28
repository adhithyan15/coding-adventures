# Reference-only execution selection: qualification scope

This note qualifies SAFEX26 §2.1's M1a selection boundary. It does not qualify
a bulk executor, native compiler, hardware instruction inspector, or the full
future execution-plan implementation.

## Implemented boundary

`BackendSelector` proposes a backend using fixed-size request/support metadata.
The engine checks implemented support and the requested requirement before
updating immutable selection information. Declined, unavailable and incompatible
proposals return typed errors without changing the previous selection. The
callback is not retained and never runs while matching. Its own work/panics
remain the caller's responsibility outside match budgets.

Only the reference interpreter exists. Required bulk/native modes fail rather
than reporting a silent fallback. Existing interpreter helpers remain available;
selection metadata is not a claim of scalar-only machine code or native-path
execution. Source inputs and captures are not passed to the selector.

## Local evidence

The implementation checkpoint is `5f8298d447047b4ceccc5181be0feead5c8bdeaa`.
Its source-only security review passed at tree
`70b9cda60a152ac7c46fbed64e5d042267a60d19`, with `execution.rs` blob
`f90b23de89755e3f85ed4eb00271b58bd1b8ae91` and `checked.rs` blob
`96812f87d81687303de9c829ad5f61959b27ef77`. The documentation finishing record
does not replace the required exact-tree release review.

- Complete package BUILD ran with `bash -e BUILD`: trace-enabled tests,
  non-trace library tests and bounded non-trace fuzz targets passed. The unit
  counts were 165 with trace and 164 without it. Long ignored campaigns were
  not newly run or counted as passes.
- Four public integration tests cover all request/proposal combinations,
  callback invocation counts, typed refusals, prior-state preservation, Unicode
  capture spans, successful usage and budget failures.
- The internal probe compares results, usage after failure, and skip accounting
  across small work/decode budget sweeps. Configuration survives the test-only
  checked-program cloning path.
- Formatting and all-target trace Clippy with warnings denied passed.
- `cargo check --locked -p safex-regex -p safex-lang` passed; existing callers
  need no source changes for default execution.
- Cargo dependency policy passed for the unchanged 71 approved names / 1,888
  manifests; CI-S17 Rust build/test policy passed. No dependency or capability
  declaration changed.

These are behavioral tests and static review, not a general correctness proof,
measured speedup, instruction-optimality result, or measured line-coverage claim.

## Additional capability analysis remains failed

The package analyzer exits 1 with 32 findings on both the preimplementation
parent and this source. Its complete output is byte-identical across those
scans. The findings are existing build-time stdout/environment access,
internal-test stdout/thread use, and three unanalysed `#[path]` redirects
(ordinary test support and Kani proof modules). The construct summary reports
no unsafe code, assembly, foreign linkage, FFI or unanalyzed runtime dependency.

This is not a clean package capability certificate or a waiver. The new
selection module adds no findings or host authority; the existing gaps remain
open. No analyzer was weakened and no broad grant was added. Any required gate
that invokes this analyzer still requires its own passing result. The unchanged
VM BUILD does not invoke that additional analyzer scan.
