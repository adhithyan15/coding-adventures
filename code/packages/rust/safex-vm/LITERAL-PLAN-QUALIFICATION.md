# Checked literal-plan preparation: qualification scope

The initial qualification missed auxiliary header state. The corrected admission
and full requalification below supersede the earlier Ready record. A valid scan
repeated exactly zero times can leave a stop table despite literal-only opcodes;
on the diagnostic `ab` case, reference workspace was 592 bytes versus 536 for
the old scalar path. This preparation slice now refuses that header before any
provider callback. It does not change reference resource accounting.

This note qualifies SAFEX26 §2.2's target-independent K1 preparation slice.
It does not qualify a bulk executor, native code generation, GPU support or a
speedup. Preparing a plan does not enable an execution backend.

## Boundary

The engine recognizes the actual immutable reference program: WholeText,
start assertion, nonempty ASCII Char sequence, end assertion and Match, without
capture slots or intervening effects. Admission explicitly supports VM ISA 1
and requires empty class/table/scan/look metadata with no history or obligation
flags. An exhaustive `Program` destructure makes new fields require review. It independently checks injected proposal
metadata and transferred empty-buffer length/capacity before filling private
literal data. The plan stays beside its owning program and has no public
transferable handle or executable constructor.

Instruction and retained literal-capacity bounds default to 65,536 each. Typed
refusals preserve the prior plan and execution selection. Provider callbacks
receive only counts/version metadata, are not retained, and never run during
matching. Their work, panics and allocations remain outside match budgets;
the capacity bound excludes allocator metadata and arbitrary provider peak use.

## Evidence

Correction checkpoint `7b90f3f0d40124790274531fc41527fdd7b24e31`, tree
`a021190558937c22a4d5420183cb008d372e17f4`, passed independent source security
review. The corrected `plan.rs` blob is
`187f90987a73167810fdb8cc50c9fa4fcd2da3db`; the public regression blob is
`df1dacff255c7e7e4e26acb4ce529e750af7a5c7`.
The subsequent final-parent-first restack onto merged inspection #23901 preserved
the complete own patch and qualified VM package bytes. Focused tests and release
checks were rerun after restacking. Main added unrelated workspace members;
SafeX packages and their test-bootstrap sources remained byte-identical.
Finishing documentation receives exact-tree
release review separately.

- Complete `bash -e BUILD` passed: 167 trace-enabled library tests, all
  integrations including four public plan tests, documentation examples,
  166 non-trace library tests and 11 bounded non-trace fuzz tests.
- The internal payload test checks all 128 ASCII bytes against the owning
  program and its checked-program clone. A future-ISA unit fixture is refused.
  The public retained-scan regression first failed on the old code, verifies
  identical opcodes but differing reference workspace, then requires refusal
  before callbacks with preserved selection/results. Public tests also cover equivalent lowered
  forms, nullable/non-ASCII/capture/extent refusals, zero/exact/one-under bounds,
  each proposal field, refused/nonempty/undersized/over-capacity buffers,
  callback counts and unchanged selection/matching/usage.
- Formatting, all-target trace Clippy with warnings denied, frontend compatibility,
  Cargo dependency policy (71 approved names / 1,896 manifests after restack), CI-S17 build/test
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
