# R0c ASCII class CPU qualification

Specification commit `ca8cef4dbe` preceded implementation. This development
slice admits unescaped alphanumeric/underscore lists and strict ranges, solitary
or inside explicit raw braces. Typed conversion preserves their source ranges;
translation produces canonical VM Set IR and always enters the checked compiler.
Aggregate source class items and both lowering walks are independently bounded.

The pinned source checks distinguish duplicate lists and equal/reversed ranges
from accepted class semantics. Historical R0a/R0b observations retain their
original profile identity. Current profiles advance to R0c, and a separate
grammar/source ledger records the change. No captures, cooked/ambient sequences,
PEG choice/repetition, class complement, names or foreign compiler is admitted.

The first package run passed all 19 unit tests, three earlier literal model
tests, one earlier native-observation test, two grammar/ledger tests and two
doctests. A new independent fixture was frozen before official execution:
SHA256 `5bc2cbd8a03ba7a4200dc78a1c06196876b44a02c7f3e33a4e5b14961921729b`,
79 patterns and 36,669 scope/text cells. Its atom memberships are independently
authored; the source parser never generates expected members. New offline tests
compare that model, the frontend and separately assembled checked reference VM
IR, including every ASCII input value, Unicode/NUL, raw compositions and the
punctuation inside `[A-z]`.

## Native reference and independent stages

The separately source-built pinned Rosie library compiled all 79 unchanged
sources. Its 27,609 native prefix queries produced all 36,669 scope/text cells
with no disagreement from the independently frozen atoms. The complete compact
projection has SHA256
`38448055c619a54023c70ea1da18677c40233ebd64c00536ed57c2797fcd92d3`.
The new offline reference test passes every retained cell and validates the
closed projection/provenance schema, source/model/runner/build hashes, byte-span
bounds and exact pattern/text/scope correspondence. The two new model tests
also pass: independent membership plus separately assembled checked reference
IR, and the same-IR query/resource schedule. Model and official tests use the
same finite cells in distinct stages; they are not 73,338 independent examples.

AtStart uses native prefix behavior. Search/WholeText are explicit host adapters
valid for this fixed-width, single-path literal/class profile, not arbitrary
PEG choices/repetition. Exact original initial/observed JSON, all 237 raw
input/stdout/stderr frames, projection bindings and inert collection source
remain under `evidence/r0c-reference/`. Native build/driver/acquisition identities
reuse the unchanged source-built R0b reference. Cargo tests never execute that
tool. This is not parity against an official prebuilt executable.

## Local qualification

The complete package BUILD (direct capability analysis, all native tests and
doctests), formatting/Clippy and repository policy results are retained under
`evidence/r0c-coverage/`. The final package includes 20 unit tests, 2 class-model
tests, 1 class-reference test, 3 earlier literal-model tests, 1 earlier native
reference test, 2 grammar/ledger tests and 2 doctests. A hard-ceiling test proves
that exactly 65,536 aggregate class items fit and one extra item refuses even
when the caller supplies `usize::MAX`; nested groups cannot reset this budget.
`cargo fmt --check -p safex-rosie` and
`cargo clippy --locked -p safex-rosie --all-targets -- -D warnings` passed.
CI-S17 passed with its seven unchanged native exceptions materialized; the
parent-bound Cargo inventory passed with 71 approved names across 1,897 manifests;
the package-scoped monkey-patch check found zero findings; lesson validation
passed. This crate adds no third-party dependency or exception. The inventory's
existing `regex-syntax` test exception belongs to another package.

The clean isolated native unit diagnostic reports `lib.rs` at 443/455 LLVM
lines (97.36%), 30/35 functions and 448/481 regions; `cpu.rs` separately reports
254/257 lines (98.83%), 28/28 functions and 241/248 regions. There are no LLVM
warnings. Unique annotated source rows are 435/442 and 245/248; source-extent
overlaps explain their difference from LLVM's line totals. The exact exports,
region/annotation reconciliation, commands, source/tool/binary/profile hashes
and check logs are retained in `evidence/r0c-coverage/`. This unit-only run uses
one fresh profile, includes owned private faults and excludes test-file,
generated-table and dependency coverage. It does not measure branches.

Coverage binds source checkpoint `cb357b64147c58bf8e311fa4962a71a07701216a`,
tree `fa901a3ba25e566bec556180b10dacbc1e14ab8f`. Subsequent offline reference
tests/evidence do not change those runtime or unit-test source bytes. The
older literal qualification remains a historical report of its own checkpoint.

The private build uses one job, no incremental compilation and no debug
information, retaining test opt-level 2, debug assertions and overflow checks.
Windows BUILD is not locally executed. Direct-package capability analysis does
not resolve its dependency-boundary G-1 gap. Finite tests are not full Rosie
compatibility, branch coverage or a performance/SIMD experiment.
