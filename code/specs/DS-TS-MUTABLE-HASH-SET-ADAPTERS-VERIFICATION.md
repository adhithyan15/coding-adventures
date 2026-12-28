# TypeScript Mutable Hash Set Adapter Verification

## Source and scope

The candidate is based exactly on reviewed open-addressing parent `286fc2d8d53dd1e3c1413289925bea8a11bbed66`, which includes separate-chaining parent `30cedbab076540b5dc24447149da342eaa3754da`. The original adapter delta was isolated from `d9b19dc095b78a04458549f9df860d39fad0e348` and applied cleanly as seven hash-set/spec paths; no hash-map benchmark descendant was included. Four downstream BUILD paths were updated for the new dist-only hash-set package contract.

The immutable `HashSet<T>` API remains exported. `OpenAddressingHashSet<T>` and `SeparateChainingHashSet<T>` expose `add`, `has`, `delete`, `clear`, `size`, `toArray`, and snapshot iteration. Both preserve first insertion order, use supplied hash/equality callbacks, support `undefined`, and reject reentrant callback operations before a nested operation changes the set. Open addressing throws `ReentrantHashTableOperationError`; separate chaining throws an `Error` stating that callbacks must not re-enter the table. Both backends reset their guard after the callback error.

## Validation

The exact hash-set `BUILD` passed 17 tests with 100% line, branch, and function coverage. The suite exercises both mutable strategies, duplicate insertion, deletion/reinsertion ordering, edge keys (`NaN`, signed zero, symbols, object identity, and `undefined`), custom equality for distinct object keys, capacity validation, callback exceptions, and callback reentrancy with no mutation and recovery.

For each strategy, the independent insertion-ordered model exhausts all 1,555 action histories of up to four operations over `add`, `delete`, and `has` on two keys. A deterministic 513-byte history compares membership, size, and order after every action. A deliberate model that counts duplicate adds as new entries disagrees with the correct model on generated operations. These are bounded checks, not a proof over all executions.

The exact hash-map parent `BUILD` passed 29 tests (96.66% line, 95.89% branch, 97.40% function coverage). The downstream in-memory data store engine `BUILD` passed 8 tests (98.66%, 95.44%, 97.01%), and the in-memory data store `BUILD` passed 5 tests (98.54%, 95.56%, 100%). Both downstream BUILD scripts were also run after deleting generated hash-set and engine `dist` directories; their updated ordering rebuilt each package before its local-file consumer installed it. Equivalent Windows script ordering was reviewed but not executed on this Linux host.

A strict NodeNext ESM consumer installed packed hash-map 0.3.0 and hash-set 0.1.0 artifacts. It compiled with strict type checking, exercised the unchanged immutable API, both mutable strategies with custom case-insensitive equality and insertion ordering, snapshots, delete/clear, and callback reentrancy. Tarball SHA-256 values:

| Package | SHA-256 |
|---|---|
| `@coding-adventures/hash-map@0.3.0` | `657e89a37bad6e671dc5bac14786721fe2fa24e2d86fed47389e6a39b8490467` |
| `@coding-adventures/hash-set@0.1.0` | `ccd2af965157a216cc11f92d3e957a3c26b8d6999b4ec123ba75c492641a55c7` |

The metadata-complete scan included all programs, scripts, boundary fixtures, `.github`, package discovery metadata, and all 203 package-local `cabal.project` files. `sync-boundary --check` passed with the existing boundary digest `e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d` and no root delta. `validate-corpus` passed with 210 cases and 328 validated files.

No SAT/SMT solver or proof claim is relevant to these implementation checks. Independent Luna review is pending. No PR was opened due the current explicit publication hold.
