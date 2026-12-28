# Pomsky P0a syntax: qualification scope

P0a is a syntax-only quoted-literal sequence recognizer using canonical generated
language-platform grammars. It exposes inert decoded literals/source byte ranges,
not a matcher, checked IR or executable artifact. The CPU-first frontend priority
in SAFEX30 is independent of the experimental CPU SIMD/shortcut branches.

Spec-first `567e689ade5c230a6e4e5b98b185bb8d440ce605` preceded implementation
`06a7d7877d349ac1c8ad54174bfc72bfc10c4f7d`. Boundary-fault amendment
`d3557e57590ae5429bfce3cd60b24cc34d9cf3a8` preceded controls
`fe0334026f947c78a1a4c6bab77081b26544c31e`, tree
`7e468a71ff673227a5ec9643a7a2e07a24b32a6b`. The latter lib.rs blob is
`3fd82115019333ee2ca31f8b9218706b2c1e183f`. Initial source review passed;
finishing changes require exact-tree release review.

## Executed checks

Rust 1.100.0, Linux x86-64: full `bash -e BUILD` passed the package's capability
check, 7 unit tests, 2 grammar/ledger integration tests and 1 documentation test.
BUILD uses opt-level 2 with debug/overflow checks enabled for this crate. Formatting
and all-target Clippy with warnings denied passed. Windows BUILD has the same
commands but was not executed locally. Cargo policy includes 71 approved names
across 1,897 manifests, with no new exception or expanded allowance. The lockfile
adds only this package/its already admitted dependencies, with no version changes.
CI-S17 and lesson validation passed. Final-head scans/reviews are separate checks.

The capability analyzer PASS covers 3 source files and absence of detected direct
host/unsafe/FFI operations in this package. Its explicit G-1 warnings leave
`grammar-tools`, `lexer` and `parser` unanalyzed. It is not a transitive capability
certificate. There is no blanket grant or waiver. Regeneration uses the existing
separate grammar-tools application; this library contains no regeneration I/O.

Canonical pair checks compare the compiled native tables to grammar-tools output.
The companion inert ledger checks exact grammar hashes, closed fields, unique
source/case identities, pinned upstream URL/digest metadata and 12 independently
authored expected value/range/refusal cases. No test rewrites expected results.
All ASCII literal values, representative Unicode, upstream whitespace, raw/cooked
quoting, multiline/comment behavior, trailing input, limits and UTF-8 boundaries
are covered by finite cases. Negative controls detect raw/cooked confusion,
shifted spans and dropped suffixes. Invalid ordinal/range/token outputs and
capacity-overflow storage refusal exercise fail-closed consumer boundaries without
global provider or allocator changes. Typed provider failures retain static
bounded diagnostics; real OOM behavior or provider correctness is not proven.

## Measured coverage and limitations

A separate native instrumented test run at `fe0334026f947c78a1a4c6bab77081b26544c31e`
passed 7 unit and 2 integration tests. LLVM 23.1.5 reports 239/239 covered
count-bearing lines before the inline test module. This prefix includes private
`cfg(test)` boundary-fault logic; generated tables, dependencies, documentation
and test bodies are excluded. It is not branch coverage or a pure-production-build
metric. The compressed annotated report, compiler/source/binary identities and
commands are retained under `evidence/p0a-coverage/`; native executables and raw
profiles remain local. This is finite diagnostic evidence, not a complete archive
or general safety proof. No upstream executable differential matching, full P0,
regex task coverage, readability, runtime speed, SIMD or GPU result is claimed.

Later direct IR compilation must establish upstream reference conformance and
matching policies, operations, refusal/empty-expression behavior and budgets;
P0a AST construction cannot bypass those future checked-construction obligations.
