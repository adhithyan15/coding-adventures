# TypeScript open-addressing hash table verification

## Source and public contract

This candidate restacks only the open-addressing delta from reviewed commit
`codex/typescript-open-addressing-hash-table@286fc2d8d53dd1e3c1413289925bea8a11bbed66`
(old parent `30cedbab076540b5dc24447149da342eaa3754da`) onto durable chaining
parent `warehouse/typescript-separate-chaining-latest-main@f48624c68e2ecbc324743fe9affdc44cc1d3f823`. The chaining parent's private
state, callback reentrancy protection, bounded growth, package metadata and
local-dependent BUILD ordering are retained. The candidate bumps the package
to 0.3.0 and adds `OpenAddressingHashTable<K, V>` and
`ReentrantHashTableOperationError`. The separate benchmark descendant
`d9b19dc` was not included; this branch adds its own opt-in benchmark script.

The open-addressing table uses caller-supplied uint32 hash and boolean equality
callbacks, linear probing with tombstones, a 0.70 live-load growth limit,
tombstone compaction, insertion-order snapshots, and runtime-private internal
state. Callback reentrancy throws the exported error before nested operations
can mutate state. Callback exceptions propagate and reset the guard.

Selection main was `b3f3369f4cf5a66a86bc3fd5c3f0458620f620a8`.
As of `origin/main@6921e6017f0286f4c586b0ccbb96105e22ff87c2`, the
17-path advance from selection main has no overlap with this candidate's
hash-map, dependent BUILD, DT18b, receipt, or backlog scope. The old chaining
parent and durable chaining parent have identical hash-map and DT18b blobs;
no old ancestry or shared-backlog replacement was replayed.

## Bounded verification

- Node 24.22.3 `hash-map/BUILD`: 29 tests passed. Package coverage was 96.66%
  lines, 95.89% branches and 97.40% functions. The open-addressing source was
  97.10% lines, 94.74% branches and 100% functions; the package BUILD's 95%
  line and branch thresholds pass.
- Independent native-`Map` model: every action history prefix of length 0
  through 4 from a seven-action alphabet was checked at capacities 2 and 4,
  for 2,801 histories per capacity (5,602 total). Each action checks ordered
  entries and size.
- Replayable 2,048-action corpus: seed `0x5eed1234`; set, delete, get and clear
  operations were compared with native `Map` after every action.
- Negative control: a faulty equality adapter that treats every key as equal
  disagrees with the ordered native-Map model.
- Targeted cases cover forced collisions and wraparound, tombstone reuse and
  compaction, growth, equal-key replacement and reinsertion order, snapshots,
  stored `undefined`, invalid callbacks and capacities, callback reentrancy,
  equality-adapter exception recovery, and hidden runtime-private state.
- The opt-in benchmark has native-Map correctness preflight and post-timing
  result checks. One local sample for 256 initial and 1,024 inserted entries:
  open addressing 3.478 ms, separate chaining 3.334 ms, native Map 0.154 ms.
  This is one descriptive run, not a portable performance claim.
- `npm pack` output installed in a strict NodeNext consumer with
  `skipLibCheck: false`; it compiled and ran immutable `HashMap`, mutable
  `SeparateChainingHashTable`, and mutable `OpenAddressingHashTable`, including
  the exported reentrancy error. Tarball SHA-256:
  `657e89a37bad6e671dc5bac14786721fe2fa24e2d86fed47389e6a39b8490467`.
- Clean dependent BUILD and BUILD_windows sequences passed for hash-set (5
  tests), in-memory-data-store-engine (8), and in-memory-data-store (5). The
  `BUILD_windows` command sequences ran on Linux; this is not a Windows-host
  result.

These are bounded model, replay, package and consumer checks, not a SAT/SMT or
global correctness proof.

## Repository metadata and publication

Metadata-complete `sync-boundary --check` passed, including package/program
BUILD and BUILD_windows discovery metadata, Haskell `cabal.project` files,
boundary fixtures, generated projections and digest pins. `validate-corpus`
passed 210 cases and 328 files. The boundary digest remains
`e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d`; no
boundary root or generated projection changed.

The candidate is stacked on the durable chaining branch. Independent exact-tree
correctness and CI-S19 security review passed; the finishing commit identifies
its final tree. No PR, merge, registry publication, Windows-host run, or hosted
CI result is claimed.
