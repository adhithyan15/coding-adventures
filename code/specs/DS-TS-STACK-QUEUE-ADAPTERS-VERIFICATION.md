# TypeScript Stack and Queue Adapter Verification

## Source and scope

The candidate was restacked on exact live main `2bc27e7b885d0490a486f3b2700b9f3ddfaa8de9` in `/dev/shm/ts-stack-queue-live`. Its original 15-path change from `2babe78508738099d3d18b6938b1056a4a1373f5` applied cleanly. Comparing the candidate paths with the current-main changes found no overlap. The package has no runtime package dependencies; its TypeScript and Node typings are development dependencies.

The API provides generic `Stack<T>` and `Queue<T>` facades with injectable storage contracts. Empty operations throw `RangeError`, while a stored `undefined` remains valid because the facade checks storage length. It checks length changes and snapshot lengths, and returns snapshot iterators. The implementation makes no thread-safety or adapter-alias mutation guarantee.

## Validation

The package `BUILD` passed on the exact restacked tree: five test groups, 98.71% line coverage, 95.24% branch coverage, and 100% function coverage. The exhaustive model checks four distinct spaces of 4,096 action histories each: built-in stack, injected array stack, built-in queue, and injected array queue. A seeded byte-operation replay runs 4,000 actions against independent native-array models. Malformed adapters and inconsistent snapshots exercise the negative controls and contract errors. Fake adapters at `Number.MAX_SAFE_INTEGER` verify that stack push and queue enqueue throw before mutating the adapter. These finite histories are bounded evidence, not a proof over all executions.

The opt-in benchmark ran 500,000 push/pop pairs and 500,000 enqueue/dequeue pairs per container. It checks ordering before and after timing. One descriptive run reported stack 56.76 ms and queue 34.02 ms for 1,000,000 operations per container. This single run does not support a general performance claim.

An isolated strict NodeNext ESM consumer installed packed tarballs and compiled and ran adapters using these exact reviewed sibling refs:

| Package | Source ref | Packed tarball SHA-256 |
|---|---|---|
| DynamicArray | `f3b948d1c231494801d056b137828b55242d0a5b` | `aca00d12441fa64cba51f2fc71f063e940135aca052ac1333798aa95624835c7` |
| LinkedList | `680d501add4c5f51bdeb39e435ae95eabb5a6d93` | `1f95e8b235133aab282367d380aab81f524d6ccb6267edfe5e8244a07f7ebeb2` |
| RingBufferDeque | `ac59bc33991e24bb823d596f4f9cd4698adeb6de` | `16826e5a07faf38beceb8266f0efb8c5a77bc4b7a8428710d39b661b958f4856` |
| Stack/Queue | current task tree | `b72fab1d39bd992635bbe9a059ba5e6021479cad09cb2c37fdc461ba2a2b9e45` |

The sibling package builds passed: DynamicArray 13 tests (98.43% lines, 98.04% branches, 100% functions); LinkedList 13 tests (100%, 98.80%, 100%); RingBufferDeque 9 tests (98.57%, 98.21%, 100%). The linked-list check used a task-local copy of the exact DynamicArray package because its local-file dependency expects a neighboring directory. The consumer exercised Stack backed by DynamicArray and DoublyLinkedList, and Queue backed by DoublyLinkedList and RingBufferDeque, including stored `undefined`, ordering, snapshots, removal, and clear.

The metadata-complete boundary scan included all `code/programs`, `code/scripts`, boundary fixtures, `.github`, package discovery metadata, and all 203 `code/packages/**/cabal.project` files. It found exactly one added root, `code/packages/typescript/stack-queue`, with no unrelated roots. `sync-boundary` updated 31 generated projection, digest, and fixture files. A subsequent `sync-boundary --check` passed, and `validate-corpus` passed with 210 cases and 328 validated files.

No SAT/SMT solver or proof claim is relevant to this finite implementation check. Independent Luna review is pending. PR creation remains held after the automatic review rejected creation; no workaround was attempted.
