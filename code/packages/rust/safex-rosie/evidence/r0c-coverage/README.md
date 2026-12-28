# R0c isolated unit coverage

One separately run, hash-verified native unit executable passed all 20 unit
tests with a fresh single LLVM profile. Source-selected report/show/export emit
no LLVM warnings. `lib.rs` reports 443/455 LLVM lines (97.36%), 30/35 functions
and 448/481 regions. `cpu.rs` reports 254/257 lines (98.83%), 28/28 functions
and 241/248 regions. No branch instrumentation was requested.

The unique annotated source-row unions are separately 435/442 and 245/248.
`unit-reconciliation.json` verifies ordinary function-source-extent line sums
against LLVM's summary and their unique union against the annotated rows.
Source/closure overlaps explain the different totals. The pure calculation at
`../r0a-coverage/reconcile.py` is hash-bound in the manifest; its frozen-export
assumptions are checked, not asserted to replace LLVM's general algorithm.

The manifest binds source commit/tree, exact library/unit-test source bytes,
generated tables, Cargo inputs, compiler/tools, binary and raw/merged profiles,
commands and the full local export. The committed selected summaries, source
regions and annotations support offline reconciliation. Local binaries/profiles
and full exports remain outside the repository; no permanent archive of them
is implied. Instrumented build-script profiles are isolated in a separate
directory and are not merged into this unit-only report.

The `.py.txt` collector is an inert development recipe for recorded local paths,
not a library dependency or host-service provider. Exact native check logs are
retained in deterministic gzip to preserve trailing blank lines byte-for-byte.
The unit run includes owned private fault hooks and excludes test-file,
generated-table and dependency coverage. Integration model/native-reference
conformance is separately documented. These finite diagnostics are not a proof,
general Rosie compatibility, Windows qualification or performance/SIMD evidence.
