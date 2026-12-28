# Borrowing the VM during a reference scan

The caller keeps the constructor result alive and borrows its VM for all
windows of a single scan. Applying `?` to the owned result would extract the
VM. The local Clippy expectation documents that choice. A failed setup
returns the original error. Every call still admits and reserves its own
workspace before searching.

A freshly compiled pattern uses Reference under Auto. Preparing a bulk
plan and selecting a backend remain separate operations. The current
scalar bulk plan accepts a restricted whole-text literal shape. Choices
with Split or Switch instructions fall outside it. This change leaves
backend selection and bulk execution alone.

## Earlier compiler observation

With Rust 1.100.0 on x86-64, the VM `src` trees compared were
`010b85f6ebce970f46f7846d5b20a9f7f71abf66` and
`4b91461833c586783f2010af2a0a3274aa9f266f`. The first scan copied a
552-byte tail after successful construction. In the second, each search
used the constructor's destination directly. The scan's stack reservation
fell from 1,336 to 792 bytes. Cleanup gained result-tag checks. The four
initial vector reservations in simple reference queries remained.

This compilation preceded the window-map integration and local lint
expectation. Final code generation may differ. No query timings were
collected for this change and these observations establish no speedup.

## Checks after integration

The VM `src` tree was `89411f6be6b6c8147200449976e491267165bfa4`
after integrating main `2b3bf1bdb36293076a3d40f22691b62b893263a6`.

- The ownership comparison covered 56 whole-text cases per configuration,
  including success, captures, typed refusals, usage and executor reports.
  Trace builds also compared instruction traces. A visitor returned an
  error during Search and EachLine. Each stopped at the first visit and
  a fresh call found both matches. This tested visitor failure without
  forcing the allocator to fail.
- The VM passed 178 trace units, 214 trace integration and documentation
  cases, 177 non-trace units and 11 non-trace bounded fuzz cases. Counts
  include repetition across modes. The 14 ignored occurrences comprise five
  long campaigns per mode and four external PCRE2 or Z3 checks.
- Instrumented coverage passed 176 trace units. Both exhaustive ambiguity
  checks ran in the full suite only. Tests reached 6,610 of 7,101 unique
  count-bearing rows across 36 source files, including 628 of 686 in
  `checked.rs` and all four added rows with counts. This includes
  interleaved test hooks and excludes separate test files and final
  inline test modules. Branch coverage and safety remain unproven.
- Pomsky passed 57 cases and Rosie passed 48. Each frontend capability
  check passed with four dependencies unanalyzed under VER08a G-1,
  including the VM. The VM capability check failed with the same 32
  findings as main. No waiver or transitive certificate follows.
- Formatting, all-target trace Clippy, five shipping library checks,
  Cargo dependency inventory, CI-S17, VM-scoped monkey-patch policy,
  lessons and diff checks passed.
