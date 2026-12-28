# Scalar K1 execution: qualification scope

This slice implements SAFEX26 §3.1: explicit execution of a prepared,
capture-free whole-text ASCII literal through a portable scalar routine.
Compilation and preparation still select reference execution. This is not
SIMD emission, native AOT, GPU support or a measured speedup.

## Contract and observations

Bulk support comes from the owning private checked plan. Required bulk
selection cannot authorize another program or a missing executor. Native
selection remains unavailable. The routine preserves input/result admission,
the reference workspace model, live-thread admission, decode-before-work
ordering, end assertion and final Match charges. It avoids allocating the
interpreter's thread lists; logical budget parity assumes required reference
allocations succeed and does not claim identical allocator/OOM behavior.

The reported APIs include typed results, usage even after failure and actual
executor entry. Admission failure reports no entered executor. Bulk scalar-test
counts are separate from logical usage and interpreter activity. Reports are
ordinary per-call diagnostic data, without clocks, global counters or host
observers; they are not CPU traces or native-code certificates. `visited`
explicitly runs the reference diagnostic regardless of selected matching mode.

## Corrected profile boundary

The initial scalar qualification omitted auxiliary header state in its parent
plan admission. A zero-repeated scan retained workspace-affecting metadata
without Scan opcodes. That earlier Ready record is superseded. The corrected
parent admits only the complete reviewed ISA-1 header, with no auxiliary tables,
capture slots, history or obligation flags. Valid ineligible computations keep
reference execution; scalar execution cannot bypass plan admission.

Corrected integration checkpoint `424e78911697bbf732d0436ed4e6250e90aa3d94`,
tree `19f07124eda022ed4421108aecd62f2656a0ffa4`, passed independent source
integration review. Its plan blob is `865f3dee1d99700db838a9c67f470ca4f80bcb8b`;
the integrated plan-regression blob is `ce8b106f7e61be8a9913759a32878d41792770b6`.
The scalar implementation's complete own patch was preserved exactly when the
corrected parent was merged. No reference accounting or scalar workspace formula
was changed. Complete corrected-branch requalification below passed and supersedes the
initial counts. The finishing documentation requires exact-tree release review.

## Local evidence

Implementation checkpoint `fc3412d843946a859971d0339448d80c0871af60`, tree
`811cbcb40344a008bba9c7dd196c0c1024a2c074`, passed source security review.
The reviewed literal executor blob is
`014d73be1afead5875ee81b63945e8ee42cfb380`; checked-pattern integration is
`a7552875a67ae4fb58ada0de7578c8d2466b7507`; execution metadata is
`a17fce050d2227faa96360915e5221a378ffe27d`. Finishing documentation requires
its own exact-tree release review.

- Complete `bash -e BUILD` passed: 170 trace-enabled library tests, every
  integration and documentation test, 169 non-trace library tests and
  11 bounded non-trace fuzz tests. Ignored long campaigns were not newly run.
- The finite semantic/event model and differential checks cover 4,606 cases:
  exhaustive small literals/inputs, work/decode cross-products, live-thread,
  workspace, input and result-byte bounds. The event model reuses the separately
  qualified reference workspace value, not an independent memory proof.
- Negative controls detect reordered decode/work charges despite equal completed
  totals, an omitted end assertion and an omitted live-thread check.
- Public tests cover actual entry versus admission refusal, usage after errors,
  Unicode/prefix cases, required modes, prepared support/proposal combinations,
  ordinary API parity and separate reference trace diagnostics.
- Formatting, all-target trace Clippy with warnings denied, frontend compatibility,
  Cargo dependency policy (71 approved names / 1,896 manifests), CI-S17 build/test
  policy and lesson-shard validation passed.

The corrected full build also runs the retained-scan and future-ISA refusals.
The additional analyzer output remains byte-identical to the prior scalar scan.

These are finite behavioral tests and static review, not a general correctness
proof, measured line coverage, SIMD execution or instruction-optimality result.

## Release restack

After checked plans merged in #23915, the final parent
`b4f4be21392adccb613e613c095a8b28d9f11158` was retained first. Squash
`e979633bcfac25a144320c77e328036abae2994c` was verified against its first
parent plus that head before the CI-S19 main bridge. The complete own patch was
preserved. VM, both frontend and test-bootstrap package trees and the locked VM
dependency closure remain byte-identical to corrected qualification `8e50456c69`.
The full-build evidence above therefore retains the same runtime/test inputs.

Post-restack checks passed: all four public plan tests, five trace scalar tests,
formatting, all-target trace Clippy, frontend Cargo check, dependency policy
(71 names / 1,896 manifests), CI-S17 and lesson validation. Final documentation
receives exact-tree review before release.

## Capability-analysis limitation

The additional analyzer still exits 1 with 32 existing baseline findings.
Fresh full-output comparison differs only in the location of the existing
`vm.rs` `#[path]` redirect warning, from line 1187 to 1199. All diagnostic
contents and the construct summary otherwise agree: no unsafe code, inline
assembly, foreign linkage, FFI or unanalysed runtime dependency is reported.

This is not a clean package capability certificate or waiver. Existing build/
test operations and unanalysed path redirects remain unresolved. No dependency,
host grant or analyzer relaxation was added, and a required failing gate cannot
be bypassed using this delta comparison.
