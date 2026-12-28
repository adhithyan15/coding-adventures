# TypeScript open-addressing hash table verification

## Source and public contract

This candidate restacks the open-addressing changes from `ba663543`
(`ca89b6c8` parent for the original candidate) onto reviewed chaining parent
`30cedbab076540b5dc24447149da342eaa3754da`. The chaining parent's private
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

Live main advanced to `3631bffdd60317d5a6f0fc61cdc96b4b4a5acf64` during this
work. Its 18 changed paths had no overlap with the 19-path chaining stack or
the current open-addressing candidate. The open-addressing branch remains
stacked on the reviewed chaining parent.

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
  open addressing 5.456 ms, separate chaining 5.542 ms, native Map 0.162 ms.
  This is one descriptive run, not a portable performance claim.
- `npm pack` output installed in a strict NodeNext consumer with
  `skipLibCheck: false`; it compiled and ran immutable `HashMap`, mutable
  `SeparateChainingHashTable`, and mutable `OpenAddressingHashTable`, including
  the exported reentrancy error. Tarball SHA-256:
  `6de80f9a000d973d2223f433a938868f89feb5bad2d0153c40ab379a5342c43c`.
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

The candidate is stacked on the reviewed chaining branch and awaits independent
review. No PR was opened; the repository's PR publication pause remains in
effect.
