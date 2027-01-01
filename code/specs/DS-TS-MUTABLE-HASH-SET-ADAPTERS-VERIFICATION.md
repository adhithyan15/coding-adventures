# TypeScript Mutable Hash Set Adapter Verification

## Source and scope

The restack begins at the durable open-addressing warehouse branch
`warehouse/typescript-open-addressing-latest-stack@00c4acc32a2289dfc945ecb94926cbbf5aa1788c`.
The adapter delta is isolated from candidate
`a456f537d277274c4af0a1d33b95bbaa23ca63ee` against its parent
`286fc2d8d53dd1e3c1413289925bea8a11bbed66`. It imports only the
hash-set adapter, package exports, tests, README, package manifest and four
downstream BUILD recipes. The candidate's other ancestry is excluded. The
immutable `hash-set.ts` and hash-map sources are unchanged. DT19's mutable
profile was committed first; the old monolithic hash-set changelog was
byte-exactly sharded with the repository's `doc-shard-cli` in a separate commit
before adding the adapter entry.

Both `OpenAddressingHashSet<T>` and `SeparateChainingHashSet<T>` delegate to
the corresponding DT18 tables. They expose `add`, `has`, `delete`, `clear`,
`size`, `toArray`, and snapshot iteration in insertion order. They support
supplied hash/equality callbacks and `undefined` as a key. Backend callback
guards reject reentrancy before nested mutation; callback-initiated side
effects outside the set are not rolled back. No thread-safety claim is made.

## Local validation

Node `v24.22.3` ran the exact package `BUILD` scripts on this source:

| Package | Tests | Coverage (line / branch / function) |
| --- | ---: | --- |
| `typescript/hash-set` | 17/17 | 100% / 100% / 100% |
| `typescript/hash-map` | 29/29 | 96.66% / 95.89% / 97.40% |
| `typescript/in-memory-data-store-engine` | 8/8 | 98.66% / 95.44% / 97.01% |
| `typescript/in-memory-data-store` | 5/5 | 98.54% / 95.56% / 100% |

Each strategy's tests compare every prefix of all 1,555 histories of up to
four `add`/`delete`/`has` actions over two keys with an independent ordered
array model. A deterministic 513-byte action history checks membership,
size and order after each operation; a deliberately duplicate-counting model
disagrees with the correct oracle. Tests also cover growth, forced collisions,
deletion/reinsertion, snapshot iteration, `NaN`, signed zero, symbols, object
identity, custom equality for distinct objects, `undefined`, bad capacities,
callback exceptions and reentrancy recovery. This is bounded model/property
and replayable byte-history evidence, not a proof over all values or runs.

The four `BUILD_windows` files are byte-identical to their matching `BUILD`
files. The engine `BUILD_windows` sequence passed on Linux. After deleting
generated hash-set and engine `dist` directories, the store
`BUILD_windows` sequence rebuilt and tested the dependent packages on Linux.
These command sequences do not establish native Windows behavior.

A separate strict NodeNext ESM consumer installed packed artifacts, compiled
under TypeScript 5.9.3, and ran the unchanged immutable set and map APIs,
both mutable strategies with custom equality and insertion order, snapshot
iteration, deletion/clearing and callback reentrancy recovery. Artifact
SHA-256 values:

| Artifact | SHA-256 |
| --- | --- |
| `@coding-adventures/hash-map@0.3.0` | `657e89a37bad6e671dc5bac14786721fe2fa24e2d86fed47389e6a39b8490467` |
| `@coding-adventures/hash-set@0.1.0` | `ccd2af965157a216cc11f92d3e957a3c26b8d6999b4ec123ba75c492641a55c7` |

## SAT feasibility and limits

These adapters are thin compositions over the existing DT18 table backends.
A SAT encoding of two bounded keys and four actions could reproduce the
exhaustive histories above, but would not model arbitrary JavaScript hash and
equality callbacks, unbounded capacity growth, or reentrant side effects.
There is no independent SAT/SMT check or solver certificate for this change.
Formalizing the backend table transition systems and callback assumptions
would be prerequisite work before a solver check could add distinct evidence.

## Repository and release gates

The package-local changelog shard check passed. After materializing all
package/program `BUILD` files, every package-local `cabal.project`, TypeScript
`tsconfig.json`, the program front doors, scripts and fixtures into the sparse
checkout, the metadata-complete `sync-boundary --check` passed with no root
delta. The boundary digest remains
`e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d`.
`validate-corpus` passed 210 cases and 328 validated files. The CI-S19 secret
scan returned zero hits, the private-commit check found no marked item, and
the trigger check found no workflow started by a branch push on the reviewed
head or then-current main `3ea93796672bfd212990f54f9d9cb7f202d71141`.
Independent Luna source and security review passed on exact source commit
`92960bb7c57814dea9b8716332297575d3833265`, tree
`6545ea2a37d4d34b7cfee15d5872d4cba50732b8`. The CI-S19 warehouse push
confirmed that remote ref, tree, spec-first trailers and six key blob SHAs.
This documentation-only SHA pin is a later commit and does not change the
reviewed source tree. No hosted CI, PR, merge, package publication or native
Windows result is claimed.
