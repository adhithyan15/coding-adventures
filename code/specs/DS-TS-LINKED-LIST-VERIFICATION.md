# TypeScript linked-list verification

## Inventory and source pin

This restack is stacked on the durable reviewed DynamicArray branch
`warehouse/typescript-dynamic-array-latest-main@cf0ca160bf839f48feeb43c39f5ea82bb58e667a`, which contains the reviewed optional-port selector fix `672ebd9760e71a243b7311ac0d14b1dbbf498623`. Only the linked-list package and profile from old reviewed feature `680d501add4c5f51bdeb39e435ae95eabb5a6d93` were transplanted; shared boundary outputs were regenerated on the current stack.
That base has no mutable singly or doubly linked-list package/API. Existing
`immutable-list-native`, `cas-list-operations`, `network-stack`, and `skip-list`
packages have separate scopes; this package does not replace them. The runtime
package has no DynamicArray dependency; its opt-in benchmark uses DynamicArray
as a development-only comparison candidate.

## Contract and complexity

The new `@coding-adventures/linked-list` package exports `SinglyLinkedList<T>`,
`DoublyLinkedList<T>`, and a shared `LinkedList<T>` interface. Both variants
keep node endpoints in runtime-private fields and never expose nodes. They
provide `length`, `len`, checked `get`/`set`, `prepend`, `append`, indexed
`insert`/`remove`, `popFront`, `popBack`, `clear`, and iteration. Element
indexes are integers in `[0, length)`; insert indexes are in `[0, length]`.
Invalid indexes and empty pops throw `RangeError` before state changes.
Iterators take shallow snapshots of element values when acquired; object
values are not deep-cloned.

Prepend, append, and popFront are O(1) for both. Singly linked get/set and
interior indexed insertion/removal walk from the head; popBack is O(n). Doubly
linked indexed operations traverse from the nearer endpoint and popBack is
O(1). Snapshot iteration uses O(n) time and temporary space for both. Details
are in [DT00 TypeScript linked list](DT00-typescript-linked-list.md).

## Verification

- Node 24.22.3: package `BUILD` passed TypeScript build and all 13 tests. The
  coverage gate passed at 100% lines, 98.80% branches, and 100% functions.
- Independent native-array model: all `1 + 14 + 14^2 + 14^3 + 14^4 = 41,371`
  histories through four actions, checked separately against both
  implementations (82,742 list-history runs). The 14-action alphabet covers
  append, prepend, insert, remove, endpoint pops, set, and clear; state and
  length are checked after each action.
- Seeded histories: 256 replayable histories per implementation, each 24–63
  actions, from seed `0x11ed2026`.
- Byte-addressable corpus: 256 replayable histories per implementation, each
  8–47 operation bytes, from seed `0x11edb17e`. A deliberately faulty singly
  linked adapter that appends twice is rejected by the same model check.
- The package was packed with `npm pack` and installed from that local tarball
  into an independent strict NodeNext consumer (`strict: true`,
  `skipLibCheck: false`). Both implementations compiled and ran through the
  shared public interface. Tarball SHA-256:
  `1f95e8b235133aab282367d380aab81f524d6ccb6267edfe5e8244a07f7ebeb2`.

- The opt-in correctness-checked benchmark ran on Node 24.22.3. Each scenario
  first checked 11 operations on a 7-element input against a native-array
  oracle, then timed 512 operations at size 256 and checked the final sequence
  again. This single local sample reported front insertion (ms): singly 0.105,
  doubly 0.090, DynamicArray 1.709, native array 0.085; middle insert/remove
  (ms): singly 0.969, doubly 1.988, DynamicArray 1.007, native array 0.160.
  These timings describe one local run and support no portable performance
  conclusion.

These are bounded model and consumer checks; no SAT/SMT solver or general proof
is claimed.

## Repository metadata synchronization and publication boundary

Adding `code/packages/typescript/linked-list` to the shared TypeScript
workspace boundary changes its digest from
`a2536662a4757e1dd2dac8cea4f28be04108bb49ae08b58c882d7df2d8d9dc45` to
`f5093cc1898fa59d9cc1074e25e3988b9c626f1ca0889783fb3f5d79c94efcc5`.
`sync-boundary --check` passes after synchronization. `validate-corpus` passes
all 210 cases and 328 files; it reports 49 boundary entries and 73 repository
source inputs.

The 31 sync paths are the canonical boundary JSON, C# and Swift embedded projections, Go/.NET/Swift/Python digest pins, and fixture cases that pin the boundary digest. They were regenerated from the current stack, not copied from old feature ancestry. No language source-input registry data or Go build-tool behavior changed. The optional-port selector fix is an explicit warehouse parent, not a merged-main claim. A disposable 109,692-file full-tree build-tool plan against that parent selected neutral conformance and left Java/Kotlin/Dart optional conformance gates off. It reported 14 directly changed and 51 affected packages. The plan used `-validate-build-files=false` only because main has an unrelated stale orphan-crate exemption; CI gate selection completed. The exact Go 1.26.1 `TestBuildToolPortConformanceSelectorsStayIndependent` test also passed. This is local plan evidence, not hosted CI or a claim that optional ports build the repository.

Independent Luna correctness/security review passed at exact staged tree `a93a456358b93ae9f14b9484dc507cbe77add12f`; this receipt-only status transition received narrow re-review. No PR, merge, hosted CI, native Windows or portable performance claim is made.
