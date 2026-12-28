# Rosie R0a syntax: qualification scope

SAFEX28 amendment `5e40157154` preceded implementation `40b606fc9f`; additional
owned-stage controls are at `0c379496dd34909ce282399fba41a73469bedc5e`.
This slice recognizes
only a solitary printable-ASCII literal or explicit raw brace groups, preserving
structure and exact source byte intervals. It exposes no matcher or checked IR.
Source inspection is not official Rosie executable conformance.

## Executed checks

Rust 1.100.0, Linux x86-64: package `bash -e BUILD`, formatting and all-target
Clippy with warnings denied passed. The final BUILD executes 9 unit, 2 grammar/ledger
integration and 1 documentation test. This crate's test profile uses opt-level 2
with debug assertions and overflow checks enabled. Windows BUILD contains the
same commands but was not executed locally.

The final capability analyzer reports PASS over 4 source files (35,193 bytes),
with no detected direct host/unsafe/FFI operations. G-1 warnings leave
`grammar-tools`, `lexer` and `parser` unanalyzed; this is not a transitive
capability certificate. No new dependency exception or allowance was added.
The final base-bound Cargo dependency inventory matches 71 approved names across 1,897 materialized
manifests. The workspace lockfile adds only this package and its dependencies;
no resolved versions changed. CI-S17 passed with its seven unchanged allowlist
entries after the first sparse-checkout pass omitted their native Dart/Wasm
paths. Those unchanged directories were materialized; no policy was relaxed.
Lesson validation passed.

Canonical native projections are byte-compared against grammar-tools output.
The separate companion ledger checks closed fields, unique identities, exact
grammar hashes, six pinned upstream source/license records and sixteen
independent value/structure/range/refusal cases. It does not modify the
twelve-family frontend migration corpus. The scratch grammar generator is an
external development application, not code in the runtime package.

Private owned fault parameters cover incorrect escape values, shifted intervals,
flattened raw structure, dropped trailing input, missing nesting admission,
inconsistent provider ordinals/ranges/kinds and refused string reservation.
They do not mutate any provider, imported module or process allocator. Ordinary
tests cover printable ASCII, representative Unicode/control/data refusals,
trivia, raw versus cooked syntax, every caller limit, hard source/nesting caps
and EOF. The first run exposed builtin brace token kinds with no custom name;
the guard and converter were corrected before the passing suite.

Owned copies of actual shared CSTs also test unexpected rule labels, node/token
substitution, missing ordinals and invalid decode ranges. This is consumer
refusal evidence, not proof that the shared provider never produces bad output.
Scoped monkey-patch policy passed with zero findings; no allowlist grew.

## Measured coverage and remaining evidence boundaries

A fresh instrumented run at `0c379496dd34909ce282399fba41a73469bedc5e` passed
9 unit and 2 integration tests. LLVM coverage for `src/lib.rs` reports 348/356
lines (97.75%), 353/376 regions (93.88%) and 25/28 functions (89.29%). This is
LLVM's reported file-summary metric. Counting unique numeric source rows in the
annotated report instead gives 341/346 (98.55%): ten parent-function/closure
line overlaps explain the difference (+7 covered and +10 total occurrences).
The committed raw final export/report and source-region reconciliation make
both measures independently inspectable. Private
`cfg(test)` fault logic is included; generated tables, dependencies and the
separate test module/integration files are excluded. This is not branch coverage
or a pure-production-build metric. Source/binary/compiler identities, exact
commands, full summary and compressed annotated lines are retained in
`evidence/r0a-coverage/`; native binaries/profiles remain local. The finishing
documentation commit does not change those compiled source files.

A reporting-only follow-up retained the actual final LLVM export, report and
profile/tool hashes. The earlier generic scratch export belonged to the first
run; the final raw export was initially used in memory rather than saved. The
rerun used the frozen profile and hash-verified binaries and exactly reproduced
the committed LLVM summary, with no builds or test execution. See the coverage
directory's README for the metric distinction and reproduction procedure.

Allocations in shared parsing/token/tree handling are not a
recoverable-OOM guarantee. Finite tests and fault controls do not prove provider
correctness or arbitrary-input safety. There are no upstream subprocess results,
matching semantics, regex task coverage, readability, speed, SIMD or GPU claims.
The package/branch still needs exact-tree independent review before release.
