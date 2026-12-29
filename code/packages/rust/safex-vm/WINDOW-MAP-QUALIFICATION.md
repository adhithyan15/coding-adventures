# Window membership during lowering

Validation visits the same immutable pattern that sizing and emission read.
A `Context` is the only kind that can start marking descendants. Without one,
the initial all-false map stays all false, so the compiler can omit the map
and its reverse walk. With any context present, lowering still computes and
consults the explicit map. Neither admission nor the runtime changes.

## Full checks before the test module moved

The VM `src` tree was `f655c3216bdf60f281dfcd4430b3ea0aee955402`
on base `466d81d8cd033a57afad711bd3c98a837e942e37`.

- The VM passed 173 trace units, 214 trace integration and documentation
  cases, 172 non-trace units and 11 non-trace bounded fuzz cases. These counts
  include repetitions across configurations. The 14 ignored occurrences were
  five long fuzz campaigns in each mode and four external engine or solver
  tests in the trace run.
- Pomsky passed 57 cases and Rosie passed 31. Both frontend capability
  checks passed within their scopes. Each left four dependencies unanalyzed
  under VER08a G-1, including the VM.
- Instrumented coverage passed 171 trace units. Two exhaustive ambiguity
  tests ran in the full suite only. Across 36 source files, the tests reached
  6,593 of 7,090 unique count-bearing rows, including 493 of 500 in
  `lower.rs` and all 12 added rows carrying counts. The counts include
  reformatted code and interleaved test hooks. They exclude separate test
  files and final inline test modules. They measure neither branch coverage
  nor safety.

## Checks after the test module moved

The final VM `src` tree is `441c400293c5c579579df061171934da10c09bd7`.
The explicit test module path had raised the VM capability analyzer's
finding count from 32 to 33. Standard child-module resolution removed that
extra finding. The analyzer still fails with the same 32 findings as the
base. No capability waiver or transitive certificate follows.

The only VM source changes since the full checks were removal of the test-only
path attribute and relocation of the unchanged test file, blob
`1f81ce16849a02f1baa86cab029ab700614393f9`. The tests retain their module,
imports and names. They do not depend on a source path. Shipping code is
unchanged. The full suite and coverage were not repeated after relocation.

All targets checked in both modes. The three focused tests passed in each.
They compare sizes, instructions, metadata and choice sites against forced
explicit maps, expose a forbidden trie and extra sites when a real window
is deliberately hidden, and check exact budgets and typed refusals.
Formatting, all-target trace Clippy, five shipping library checks, Cargo
dependency inventory, CI-S17, VM-scoped monkey-patch policy, lessons and
diff checks passed.

No timing comparison was run for this change. The checks establish no
speedup or universal performance guarantee.
