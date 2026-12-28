# Rosie R0a syntax: qualification scope

SAFEX28 amendment `5e40157154` preceded implementation. This slice recognizes
only a solitary printable-ASCII literal or explicit raw brace groups, preserving
structure and exact source byte intervals. It exposes no matcher or checked IR.
Source inspection is not official Rosie executable conformance.

## Executed checks

Rust 1.100.0, Linux x86-64: package `bash -e BUILD`, formatting and all-target
Clippy with warnings denied passed. BUILD executes 8 unit, 2 grammar/ledger
integration and 1 documentation test. This crate's test profile uses opt-level 2
with debug assertions and overflow checks enabled. Windows BUILD contains the
same commands but was not executed locally.

The capability analyzer reports PASS over 4 source files (31,920 bytes at that
check), with no detected direct host/unsafe/FFI operations. G-1 warnings leave
`grammar-tools`, `lexer` and `parser` unanalyzed; this is not a transitive
capability certificate. No new dependency exception or allowance was added.
Cargo dependency inventory matches 71 approved names across 1,896 materialized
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

## Remaining evidence boundaries

Coverage is collected separately before delivery; no unmeasured percentage is
claimed here. Allocations in shared parsing/token/tree handling are not a
recoverable-OOM guarantee. Finite tests and fault controls do not prove provider
correctness or arbitrary-input safety. There are no upstream subprocess results,
matching semantics, regex task coverage, readability, speed, SIMD or GPU claims.
The package/branch still needs exact-tree independent review before release.
