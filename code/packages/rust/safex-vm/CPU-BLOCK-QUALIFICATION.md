# CPU block execution: qualification scope

This slice implements SAFEX26 §3.2 for a prepared K1 whole-text ASCII literal.
The safe Rust mismatch-mask kernel is a precompiled CPU strategy, separate from
semantic IR, per-pattern native AOT and future GPU lowering. Blocks remain off
by default. Compilation/preparation retain Reference; callers explicitly select
Bulk and separately allow CPU blocks. Other computations retain reference.

## Corrected boundary and functional evidence

Correction integration `006a49d06668570232b52958c2d200aec4194fda`, tree
`127e3ae74c1732419107bb1f9d04b5bb459e5b2b`, passed independent source review.
It preserves the complete reviewed M3 patch and seeded tests while incorporating
the corrected common ISA/header guard. The earlier plan/scalar Ready records
were superseded after unused scanner metadata exposed a workspace gap; this
slice does not change reference accounting or broaden that corrected profile.

- Complete `bash -e BUILD` passed: 174 trace-enabled and 173 non-trace library
  tests, every integration/doc test, and 11 bounded non-trace fuzz tests.
- The event model/differentials cover 77,042 finite cases and 2,048 deterministic
  seeded longer cases. Workspace remains a separately qualified shared model,
  not an independent memory proof. All 65,536 masks and 65,536 byte pairs are
  checked. Negative controls detect bad masks and work performed without full
  block-budget admission, in addition to scalar event-order controls.
- Boundary/mismatch/Unicode tests preserve typed failures, all logical usage and
  valid UTF-8 spans. A complete block upper bound must fit before calling the
  kernel; near limits and on tails, execution follows the scalar schedule.
- Formatting, all-target trace Clippy with warnings denied, frontend Cargo check,
  dependency policy (71 names / 1,896 manifests), CI-S17 and lessons passed.
  Ignored long campaigns and measured line coverage are not newly claimed.

The exact source blobs and retained observation records are in the
[evidence manifest](evidence/cpu-literal-v1/manifest.json). Final documentation
and evidence receive their own exact-tree release review.

## Actual target observations

A fresh optimized x86-64 baseline build used Rust 1.100.0, no trace feature,
overflow checks enabled and debug assertions disabled. Its three public native
integration tests, six literal-model tests and exhaustive kernel test passed.
Positive call assertions identify completed kernel calls. The linked function
independently disassembles to two `movdqu` loads, `pcmpeqb`, `pmovmskb`, `not`,
and `ret`: six instructions through return, excluding alignment traps/padding.

The [disassembly](evidence/cpu-literal-v1/vm-kernel-disassembly.txt), compiler,
source and binary hashes are retained separately from reports. A portable
kernel ID/count alone does not certify this ISA. No hardware trace/counters,
other CPU target, GPU execution or global instruction-optimality result is
claimed. Non-x86 emission/execution was not run. Binary files are not shipped in
this package; these records are not a complete archival artifact.

## Exploratory performance and remaining gaps

The [protocol](evidence/cpu-literal-v1/PROTOCOL.md), [raw samples](evidence/cpu-literal-v1/samples.jsonl)
and [per-cell results](evidence/cpu-literal-v1/summary.json) describe 49 synthetic
cells on one pinned AMD EPYC 9V74 core in a shared cloud environment. Preparation
is excluded. Rust regex 1.13.1 has a different resource/output contract and may
use its own ISA dispatch. Do not pool these cells into a coverage or engine-wide
speed claim. Values below are per-call median nanoseconds for exact hits:

| ASCII bytes | Reference | Scalar | Blocks enabled | Rust regex |
| --- | --- | --- | --- | --- |
| 8 | 546.18 | 84.79 | 82.67 | 40.68 |
| 16 | 835.71 | 96.98 | 63.89 | 55.04 |
| 17 | 1021.40 | 115.11 | 71.60 | 54.87 |
| 32 | 1444.01 | 132.00 | 68.70 | 87.55 |
| 64 | 2279.74 | 169.06 | 78.43 | 144.15 |
| 256 | 9159.43 | 692.94 | 124.18 | 767.95 |
| 1024 | 37839.81 | 2279.53 | 294.79 | 5609.97 |

The 8-byte row executes no block. For the 1,024-byte exact hit the block path
was about 0.295 microseconds, versus 2.28 scalar and 5.61 Rust regex. This gain
includes a specific admitted computation and says nothing about general H1 or
language/frontend coverage. Reference-versus-bulk gains include interpreter and
allocation avoidance; only the block/scalar ablation isolates the strategy.

Seven cells had a higher block-enabled median than scalar, mostly early misses;
raw ranges and a zero-block case preclude treating all differences as stable
kernel regressions. Wrong-length 1,024-byte inputs remain a clear investigation
point: approximately 0.23–0.28 microseconds versus 0.009–0.010 Rust regex. The
current ordinary query still computes exact usage that it discards. Any cheaper
unreported predicate must first prove the complete resource schedule fits, keep
operation/input/result admission, preserve typed failures and expose truthful
observations for its actual strategy. Detailed reported queries must retain
their existing resource contract. No such shortcut is implemented in this slice.

## Existing capability-analysis gaps

The additional analyzer still exits 1 with 32 existing baseline findings. Output
is byte-identical to the earlier M3 scan; relative to the pre-scalar baseline,
only the existing `vm.rs` path-warning location moved from 1187 to 1213. No
unsafe code, assembly, foreign linkage, FFI, runtime dependency or host authority
was added. Build/test operations and unanalysed path redirects remain unresolved.
This is no clean capability certificate or waiver of a required gate.
