# Checked literal-plan preparation: qualification scope

The initial checkpoint below did not test auxiliary header state. A subsequent
regression found a valid zero-repeated scan with literal-only opcodes but extra
reference workspace. Admission has been narrowed to the complete reviewed ISA-1
header; the new header/ISA regression checks pass. Complete requalification of
this correction is pending and the old Ready record must not be used to release
the corrected branch.

This note qualifies SAFEX26 §2.2's target-independent K1 preparation slice.
It does not qualify a bulk executor, native code generation, GPU support or a
speedup. Preparing a plan does not enable an execution backend.

## Boundary

The engine recognizes the actual immutable reference program: WholeText,
start assertion, nonempty ASCII Char sequence, end assertion and Match, without
capture slots or intervening effects. It independently checks injected proposal
metadata and transferred empty-buffer length/capacity before filling private
literal data. The plan stays beside its owning program and has no public
transferable handle or executable constructor.

Instruction and retained literal-capacity bounds default to 65,536 each. Typed
refusals preserve the prior plan and execution selection. Provider callbacks
receive only counts/version metadata, are not retained, and never run during
matching. Their work, panics and allocations remain outside match budgets;
the capacity bound excludes allocator metadata and arbitrary provider peak use.

## Evidence

Implementation checkpoint `bc491522729e92a3ef9536c6a4d80a95c1654364`, tree
`2348e76f0fecc93eef5d35a65ac509dc999212cc`, passed source security review.
The reviewed `plan.rs` blob is `7e91999a93022d464d1c24d6d7bbb604d6c18805`;
`checked.rs` is `d13834a55215ed4ce3d4a0e80333d0cf306b612f`.
The finishing documentation still requires exact-tree release review.

- Complete `bash -e BUILD` passed: 166 trace-enabled library tests, all
  integrations including three new public plan tests, documentation examples,
  165 non-trace library tests and 11 bounded non-trace fuzz tests.
- The internal payload test checks all 128 ASCII bytes against the owning
  program and its checked-program clone. Public tests cover equivalent lowered
  forms, nullable/non-ASCII/capture/extent refusals, zero/exact/one-under bounds,
  each proposal field, refused/nonempty/undersized/over-capacity buffers,
  callback counts and unchanged selection/matching/usage.
- Formatting, all-target trace Clippy with warnings denied, frontend compatibility,
  Cargo dependency policy (71 approved names / 1,888 manifests), CI-S17 build/test
  policy and lesson-shard validation passed.

Ignored long campaigns were not newly run. This is not a measured line-coverage
result, general proof, native-execution result or instruction-optimality claim.

## Unresolved baseline capability findings

Fresh scans with the same additional package analyzer exit 1 on both baseline
and implementation, with byte-identical complete output: 32 existing findings
for build stdout/environment operations, internal-test stdout/thread operations
and three unanalysed `#[path]` redirects. No unsafe code, assembly, foreign
linkage, FFI or unanalysed runtime dependency is reported. This slice adds no
finding, dependency or host authority.

These results are not a clean package capability certificate or waiver. The
baseline gaps remain unresolved, and no required failing gate may be bypassed.
