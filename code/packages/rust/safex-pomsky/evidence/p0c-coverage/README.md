# P0c isolated native source coverage

Source checkpoint `386a356fb6d4cd3df671d19c0677f0fc552f3d13`, tree
`a6dfd1a650af86e9f8474236e1c6834db57489f7`, preserves every production Rust
blob from independently reviewed `0c8395c935`; subsequent changes improve owned
malformed-CST/source/endpoint tests and clarify allocation order only.

The native unit executable was built with Rust 1.100.0, instrument-coverage,
test opt-level 2, debug assertions and overflow checks, no debug information,
no incremental compilation and one job. A hash-bound copy is retained outside
the regenerable target. It ran all 21 unit tests alone into one fresh profile;
build-script profiles are separated. The trusted installed LLVM23.1.5 tools
exported/reported only lib.rs, cpu.rs and classes.rs, with empty stderr throughout.
No build or test process is invoked by the inert collector text in this folder.

| Source | LLVM lines | Functions | Regions | Unique annotated rows |
| --- | --- | --- | --- | --- |
| classes.rs | 307/319 (96.24%) | 19/21 | 344/374 | 302/312 |
| cpu.rs | 244/247 (98.79%) | 24/25 | 221/226 | 234/236 |
| lib.rs | 497/497 (100%) | 25/25 | 462/462 | 486/486 |

These are file-summary metrics, not branch coverage or a pure-production-build
measurement. Owned private cfg(test) faults are included. lib.rs additionally
contains inline P0a unit-test bodies, so its 100% cannot be represented as a
production-only score. Separate test files, generated tables and dependencies
are excluded. Ordinary code-region extent groups reproduce each LLVM line
count here; their union reproduces unique annotated source rows. Closure/source
extent overlaps account for the different totals.

The earlier combined development report used five unit/integration objects and
different cfg(test)/non-test source mappings. Its classes.rs file summary was
287/319 while its unique row union was 302/312, despite empty LLVM stderr.
Those distinct metrics are not substituted for this clean isolated-unit report;
the historical combined exports/profiles remain local research diagnostics under
/workspace/safex-work/pomsky-p0c/coverage-final, not a complete retained binary
artifact. Independent membership/native-reference conformance remains separately
qualified through every retained cell, rather than credited as unit coverage.

The expected red CR log records a discarded draft hypothesis before the reviewed
source checkpoint; its corrected regression then passed. It is not a failing
final qualification test or a claim to retain that discarded draft's native
binary. Complete current BUILD/check logs preserve exact bytes in deterministic
gzip, including trailing blank lines. This evidence is finite testing, not a
correctness/compatibility proof or performance/SIMD experiment. Shared-provider
allocation exhaustion and capability dependency G-1 analysis remain unresolved.
