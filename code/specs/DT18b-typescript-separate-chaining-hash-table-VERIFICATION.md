# TypeScript separate-chaining hash table verification

## Source and public contract

The candidate is restacked onto exact live main commit
`8b4f380bc375b715985b4fff53bc390d3907b2f2` from reviewed feature
`codex/typescript-separate-chaining-hash-table@30cedbab076540b5dc24447149da342eaa3754da`
(common base `6b6203e1d578881d50059bdc34cea3c3a6e306ea`). The changed
hash-map and dependent package paths were unchanged between that base and main;
only feature paths were restored, while the shared backlog was reconciled.
As of `origin/main@b3f3369f4cf5a66a86bc3fd5c3f0458620f620a8`, the
advance from the selection main changed 207 paths but none in this candidate's
hash-map, dependent BUILD, DT18b, receipt, or backlog scope.
It adds a mutable
`SeparateChainingHashTable<K, V>` to existing `@coding-adventures/hash-map`;
its immutable `HashMap` API remains unchanged. The open-addressing branch
`ba663543f7738bbfd54bdf83abef804034fe171d` was not modified.

The table uses caller-supplied uint32 hash and boolean equality callbacks,
separate collision chains, 0.75 load-factor growth, insertion-order snapshots,
and checked capacity limits. Equal-key updates preserve the first stored key
and position; deletion followed by reinsertion moves the key to the end. The
existing `has` method distinguishes absence from a stored `undefined` value.

Both callbacks run behind a non-reentrancy guard. Calling any public method or
getter from either callback throws `Error` before mutation; the guard resets in
a `finally` block after callback exceptions. Hash/equality congruence and
callback stability remain caller obligations. Internal buckets, entries and
helpers use runtime private fields/methods.

## Bounded verification

- Node 24.22.3: package `BUILD` passed all 17 package tests. Overall package
  coverage was 96.21% lines, 97.14% branches and 95.74% functions; the mutable
  table source was 98.73% lines, 98.18% branches and 100% functions.
- Independent native-`Map` model: every action history of length 0 through 4
  from a seven-action alphabet was checked at initial capacities 2 and 4. This
  is 2,801 histories per capacity, 5,602 total, with map contents and size
  checked after each action.
- Independent custom-equality model: distinct object instances with equal
  numeric IDs were checked against a normalized native `Map<number, string>`
  for every history of length 0 through 3 from a six-action alphabet: 259
  histories, comparing entries and size after each action.
- Replayable 2,048-action corpus: the table was compared with native `Map`
  after every set, delete, get and clear action, using seed `0x5eed1234`.
- Negative control: an equality adapter that reports every key equal is
  rejected by comparison with native `Map`; the native model retains distinct
  keys while the faulty table does not.
- Targeted tests cover forced collisions and deletion at chain head/middle/tail,
  resizing at the 0.75 boundary, object-key custom equality, `undefined`
  values, snapshots, reentrant hash/equality callbacks, callback recovery,
  uint32 validation, adapter-throw guard recovery, non-power-of-two growth
  from initial capacity 600,001 through the 450,001-entry threshold to the
  1,048,576 maximum, and runtime-private internal state.
- The opt-in benchmark compared 256 initial entries plus 1,024 insertions,
  lookups and deletions with native `Map`. It ran preflight workloads against a
  native-Map oracle and checked final entries before reporting one local sample:
  separate chaining 4.432 ms, native Map 0.156 ms. This is a single descriptive
  sample, not a portable performance claim.
- `npm pack` output installed in an independent strict NodeNext consumer
  (`strict: true`, `skipLibCheck: false`). The consumer compiled and ran both
  mutable `SeparateChainingHashTable` and immutable `HashMap` APIs. Tarball
  SHA-256: `a352dff23ab538253a14e97f0e9fb30de36314bb052f9f8c3fb5b0d1c3d4d5a0`.
- Clean dependent build ordering: the three scoped dependents are `hash-set`,
  `in-memory-data-store-engine`, and `in-memory-data-store`. Ran all six
  corresponding `BUILD` and `BUILD_windows` scripts after hash-map `BUILD`.
  Each installs and builds hash-map before installing/compiling dependent
  packages. All six command sequences passed in this Linux environment:
  hash-set 5/5 tests, data-store-engine 8/8, and data-store 5/5. The
  `BUILD_windows` files contain the same npm command sequence; they were run on
  Linux, so this checks their ordering but does not claim a Windows host run.

These are bounded histories and consumer checks, not a SAT/SMT or global proof.

## Repository metadata and publication

`sync-boundary --check` passes against complete metadata, including all package
`BUILD`/`BUILD_windows` files and Haskell `cabal.project` files. The hash-map
root already exists on exact main, so no boundary root or generated projection
changed. `validate-corpus` passes 210 cases and 328 files; the boundary digest
is `e671510de35cc862bec044c2ee627eab831880c0fcce51cd3ad451370692040d`.

Independent exact-tree correctness and CI-S19 security review passed on the
staged candidate; the finishing commit identifies its final tree. No hosted
CI, registry publication, PR, or Windows-host execution is claimed; the Linux
`BUILD_windows` runs check command order only.
