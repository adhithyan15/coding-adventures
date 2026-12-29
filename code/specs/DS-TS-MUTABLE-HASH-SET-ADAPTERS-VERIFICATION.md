# TypeScript Mutable Hash Set Adapter Verification

## Source and scope

This current-main restack is based on durable open-addressing branch `warehouse/typescript-open-addressing-latest-stack@00c4acc32a2289dfc945ecb94926cbbf5aa1788c`, which contains durable separate chaining. The reviewed adapter feature commit `a456f537d277274c4af0a1d33b95bbaa23ca63ee` is one commit after old OA candidate `286fc2d8d53dd1e3c1413289925bea8a11bbed66`; only its HashSet adapter, dependent BUILD ordering, spec and receipt delta was transplanted. Main at preparation was `6921e6017f0286f4c586b0ccbb96105e22ff87c2`; HashSet source and dependent package sources had no overlap. The immutable API is preserved.

The immutable `HashSet<T>` API remains exported. `OpenAddressingHashSet<T>` and `SeparateChainingHashSet<T>` expose `add`, `has`, `delete`, `clear`, `size`, `toArray`, and snapshot iteration. Both preserve first insertion order, use supplied hash/equality callbacks, support `undefined`, and reject reentrant callback operations before a nested operation changes the set. Open addressing throws `ReentrantHashTableOperationError`; separate chaining throws an `Error` stating that callbacks must not re-enter the table. Both backends reset their guard after the callback error.

## Validation

The exact hash-set `BUILD` passed 17 tests with 100% line, branch, and function coverage. The suite exercises both mutable strategies, duplicate insertion, deletion/reinsertion ordering, edge keys (`NaN`, signed zero, symbols, object identity, and `undefined`), custom equality for distinct object keys, capacity validation, callback exceptions, and callback reentrancy with no mutation and recovery.

For each strategy, the independent insertion-ordered model exhausts all 1,555 action histories of up to four operations over `add`, `delete`, and `has` on two keys. A deterministic 513-byte history compares membership, size, and order after every action. A deliberate model that counts duplicate adds as new entries disagrees with the correct model on generated operations. These are bounded checks, not a proof over all executions.

The exact hash-map parent `BUILD` passed 29 tests (96.66% line, 95.89% branch, 97.40% function coverage). The downstream in-memory data store engine `BUILD` passed 8 tests (98.66%, 95.44%, 97.01%), and the in-memory data store `BUILD` passed 5 tests (98.54%, 95.56%, 100%). The updated downstream BUILD scripts ran on Linux with the required local-file dependency order. Equivalent Windows script ordering was reviewed but not executed on this Linux host.

A strict NodeNext ESM consumer installed packed hash-map 0.3.0 and hash-set 0.1.0 artifacts. It compiled with strict type checking, exercised the unchanged immutable API, both mutable strategies with custom case-insensitive equality and insertion ordering, snapshots, delete/clear, and callback reentrancy. Tarball SHA-256 values:

| Package | SHA-256 |
|---|---|
| `@coding-adventures/hash-map@0.3.0` | `657e89a37bad6e671dc5bac14786721fe2fa24e2d86fed47389e6a39b8490467` |
| `@coding-adventures/hash-set@0.1.0` | `ccd2af965157a216cc11f92d3e957a3c26b8d6999b4ec123ba75c492641a55c7` |

From a metadata-complete sparse checkout, `sync-boundary --check` passed with unchanged digest `e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d`. `validate-corpus` passed with 210 cases and 328 validated files.

No SAT/SMT solver or proof claim is relevant to these implementation checks. Independent Luna correctness/security review passed at exact staged tree `1e0e9bec78ca7b635259e62836d63ce38f1f00ce`; the receipt-only status transition is separately reviewed. No PR was opened; the feature is held on a durable warehouse branch.
