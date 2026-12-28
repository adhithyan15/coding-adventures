# R0b source coverage diagnostic

The conservative headline is the **unit-only** report: `cpu.rs` has 224/227 LLVM
lines (98.68%), 26/26 functions and 206/212 regions. Its fresh single profile and
hash-verified native unit executable report no LLVM warnings. Unique annotated
rows are 217/220. `lib.rs` reports 348/356 LLVM lines and 341/346 unique rows.

`unit-export-summary.json`, `unit-report.txt`, `unit-*-source-regions.json.gz`
and `unit-*-lines.txt.gz` are the actual selected exports and rendered source.
`unit-reconciliation.json` independently checks ordinary code-region line sums
against LLVM's summary, then checks their unique union against rendered rows.
The pure calculation is the inherited `../r0a-coverage/reconcile.py`, hash-bound
in `manifest.json`. It is specific to these frozen exports, not a general
replacement for LLVM's algorithm. Overlapping function/closure source extents
explain why LLVM line totals differ from the union of unique source rows.

The unsuffixed/final artifacts are a separate combined four-object diagnostic,
with 226/227 `cpu.rs` lines. It emits two hash-zero profile mapping warnings.
`mismatch-attribution.json` retains per-object report/dump commands: both name
the same `CompiledPattern::translation` symbol in the official-observation and
grammar test objects. Unit and model objects report without warnings. The
combined export retains covered accessor instances with counts one and nine.
All actual stderr is retained, including empty unit-only streams. These warning
artifacts are not labeled a clean aggregate or pooled with the unit-only result.

The manifest binds source commit/tree, all relevant Rust sources, Cargo lockfile,
tools, binaries, fresh raw/merged profiles, exact commands and full local exports.
The eight combined raw profiles include four instrumented build-script profiles;
coverage selection uses only the four native test objects and two library source
files. One separately executed unit binary produced the unit-only profile.
No source was recompiled or changed between those reporting stages.

The `.py.txt` collectors are inert development recipes for the recorded local
paths; they are not imported by the package, do not run upstream Rosie, and are
not shipping host-service providers. The retained qualification logs are local
check outputs, not CI or Windows results. Binary/profile/full-export files remain
outside the repository and may outlive this environment only by explicit archival.
The committed source-only exports and annotations can be reconciled offline.

Both diagnostics include owned private fault hooks and exclude test-file,
generated-table and dependency coverage. No branch coverage instrumentation or
performance measurement was requested. Independent model and retained native
reference conformance remain separate finite evidence stages.
