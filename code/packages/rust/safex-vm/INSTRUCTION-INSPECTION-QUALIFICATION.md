# Bounded VM instruction inspection: qualification scope

This slice implements SAFEX26 §7.1. It exposes the checked VM instruction
sequence through an explicit injected visitor. It does not implement native
disassembly, an execution trace, accelerated execution or GPU lowering.

## Implemented boundary

`inspect_instructions` visits the actual validated program in PC order. Its
immutable records contain PC, a fixed opcode name, modelled program weight and
reference thread charge. They contain no literal/class payload, input or capture
text and grant no mutation or execution authority. Logical charges are not
hardware instruction counts; scan/window work can be charged elsewhere.

The per-call record cap is checked before the next callback. A visitor refusal
includes that record in the delivered count and stops later callbacks. Errors
have fixed messages and typed reasons. Inspection does not allocate in the core,
retain a visitor, enter matching, or change selection or matching state. The
visitor's own work, allocations, I/O and panics remain outside match budgets.

## Local evidence

The implementation checkpoint is `036994af6d591a3de9628d6018e91e952e0aacfe`,
tree `0ce5052d2dfa8a5051675e7a225cde57db8881d2`. The source-only security review
passed that checkpoint, including `inspection.rs` blob
`7e2443d2fab77043adf726abdcac7dd050191437` and `checked.rs` blob
`ce27cdaaba21ccc6fd9c0bd0ec73de7c00b2ac08`. This finishing documentation does
not replace the required exact-tree release review.

- The complete package `bash -e BUILD` passed: 165 trace-enabled library tests,
  every integration suite including the five new inspection tests, documentation
  tests, 164 non-trace library tests and bounded non-trace fuzz targets.
- Inspection tests check actual ordered opcode metadata, repeatability across
  modes, class/capture costs, zero/exact/one-under limits, every refusal position,
  cap-before-callback precedence and unchanged matching/usage after inspection.
- Formatting, all-target trace Clippy with warnings denied, and
  `cargo check --locked -p safex-regex -p safex-lang` passed.
- Cargo dependency policy passed for 71 approved names / 1,888 manifests;
  CI-S17 Rust build/test policy and lesson-shard validation passed. No dependency
  or capability declaration changed.

Ignored long fuzz campaigns were not newly run. These results are not a measured
line-coverage result, general correctness proof, speedup, native execution or
instruction-optimality claim.

## Capability-analysis limitation

The additional package analyzer exits 1 with 32 findings on both the archived
baseline and this implementation. Fresh scans with the same analyzer produce
byte-identical complete output: existing build stdout/environment operations,
internal-test stdout/thread operations and three unanalysed `#[path]` redirects.
The scan reports no unsafe code, assembly, foreign linkage, FFI or unanalysed
runtime dependency. No finding, grant or host authority is added by this slice.

The package does not have a clean capability certificate. These baseline gaps
remain unresolved; this delta comparison is not a waiver or permission to
bypass a required failing gate. No analyzer or policy was weakened.
