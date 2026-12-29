# TypeScript Stack and Queue Adapter Verification

## Source and scope

The 14 package paths match reviewed candidate `codex/ds-ts-stack-queue-adapters@df8ae1916bc28621e9bc4734094bc68a9b9981c1` (one feature commit over old main `2bc27e7b885d0490a486f3b2700b9f3ddfaa8de9`). This restack has a spec-only commit on durable deque `warehouse/typescript-ring-buffer-deque-latest-stack@e6e1ad418ac91ed921a693d4816d23b4506911ea`. Current origin/main was `e839d849118437ba45b9c0d3f66885127b6a2be8` at the source audit. There is no runtime sibling dependency. The 31 shared boundary/projection/fixture paths were regenerated from the full current stack.

The narrow injected storage contracts check length, mutation deltas, and snapshot size. Empty removal/peek throws `RangeError`; stored `undefined` is valid. Iterators snapshot the order. The facades do not promise thread safety, reentrancy, or protection from mutation through an adapter alias.

## Validation on this restack

Node 24.22.3 `bash BUILD` passed five test groups, 98.71% line, 95.24% branch, and 100% function coverage. Native-array models covered four spaces of 4,096 histories each (built-in/injected stack and queue); seeded byte-operation replay ran 4,000 actions. Malformed adapters, inconsistent snapshots, stored `undefined`, clear/reuse, and fake `Number.MAX_SAFE_INTEGER` lengths checked negative contracts and pre-mutation bounds. These finite histories are bounded evidence, not proof. SAT/SMT was not run.

Sibling `BUILD` gates passed on this stack: DynamicArray 13 tests (98.43% lines, 98.04% branches); LinkedList 13 (100%, 98.80%); RingBufferDeque 9 (98.57%, 98.21%). An isolated strict NodeNext ESM consumer installed four local packed tarballs and compiled/ran Stack backed by DynamicArray and DoublyLinkedList, and Queue backed by DoublyLinkedList and RingBufferDeque. It checked empty errors, stored `undefined`, order, snapshot iteration after mutation, clear, and reuse.

| Package | Exact stack source ref | Packed tarball SHA-256 |
|---|---|---|
| DynamicArray | `cf0ca160bf839f48feeb43c39f5ea82bb58e667a` | `aca00d12441fa64cba51f2fc71f063e940135aca052ac1333798aa95624835c7` |
| LinkedList | `610d5706f2d064e157f6898a0ca2c8a79f14758b` | `1f95e8b235133aab282367d380aab81f524d6ccb6267edfe5e8244a07f7ebeb2` |
| RingBufferDeque | `e6e1ad418ac91ed921a693d4816d23b4506911ea` | `16826e5a07faf38beceb8266f0efb8c5a77bc4b7a8428710d39b661b958f4856` |
| Stack/Queue | this staged source tree | `b72fab1d39bd992635bbe9a059ba5e6021479cad09cb2c37fdc461ba2a2b9e45` |

The correctness-checked benchmark reran on Node 24.22.3 at 500,000 push/pop pairs and 500,000 enqueue/dequeue pairs: built-in stack 28.43 ms; built-in queue 68.58 ms. This is one descriptive run with no general throughput or CPU-cache inference.

The full checkout boundary scan found one new root, `code/packages/typescript/stack-queue`. `sync-boundary` regenerated 31 paths; `sync-boundary --check` passed. `validate-corpus` passed 210 cases/328 files with boundary SHA-256 `1bb04299f6cb855c7e7897512d663d83391748a67a41d428d0470fd8ae9d1bab`.

Go 1.26.1 `TestBuildToolPortConformanceSelectorsStayIndependent` passed. A disposable commit of the exact staged tree was checked out with the complete 203 `cabal.project` metadata set and 6,539 discovered packages. Actual Go `-emit-plan -diff-base e6e1ad418ac91ed921a693d4816d23b4506911ea` reported 14 directly changed/50 affected packages: neutral build-tool conformance true; optional Java, Kotlin, and Dart build-tool conformance false. `-validate-build-files=false` bypassed unrelated stale current-stack BUILD exemption validation, so this establishes gate selection, not a complete BUILD validation. The 14 package blobs and 31 generated paths are checked on this tree. Native Windows `BUILD_windows` ordering was reviewed, but no Windows run was made. Independent Luna source/security review passed at exact staged tree `548d89bb1949d67e7ab273d106fb9e58c867b2b3`; remote verification awaits commit/upload. This is durable branch work with no PR, hosted CI, merge, registry, or publication claim.
