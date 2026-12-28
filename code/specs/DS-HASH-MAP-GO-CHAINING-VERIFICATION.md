# Go separate-chaining HashMap verification

## Source and contract

The new module `code/packages/go/separate-chaining-hash-map` is stacked on
reviewed adapter verification
`warehouse/go-hashmap-state-model@54a9fddbdcda5775f8947b3a9bf732e695adb7d2`.
Main was `3dd129094c8df40cff778d2dddd640af9d76e2e2` at selection. The
existing Go 1.23 adapter `hash-map` source/go.mod are unchanged. The new Go
1.26 module explicitly depends on DT17's `hash-functions.Fnv1a32`; its bucket
selection, bucket-slice chains and rehash logic do not delegate to Go's map.
Main advanced to `1e55e8dd74f7dbaca595942dbc2f688bf70d4f05` at the
final as-of check through a Warrant parser change; the intervening diff is
disjoint from this module, DT17, adapter, backlog, spec and receipt paths.

Initial bucket capacity is checked in 1..`1<<20`; default is 16. A distinct
insert at load one grows buckets before insertion until the max bucket count,
then chains may grow longer. The max bounds bucket headers, not entry count.
Keys/Entries are sorted copied snapshots. Generic values remain shallow
copies; there is no live iterator or synchronization in this variant.

## Independent bounded evidence

- A raw-byte association-list oracle uses neither the production hash nor
  bucket layout. It checks Get/Has/Size and sorted copied Keys/Entries after
  every prefix of all 8-action **mutation** histories of length 0..5:
  37,449 histories and 181,896 non-empty prefixes. Five Set variants, two
  Deletes and Clear cover nil/empty aliasing, ASCII and binary keys, overwrite
  and removal.
- Fixed seed `0x18A5E` runs 512 deterministic 64-byte histories (32,768
  command prefixes). The same replay driver starts at capacity two and checks
  independently modeled growth/load factor after each step. It includes
  Get, Clone mutation, Clear, binary-key Delete and returned-key mutation.
- Directed tests check invalid initial capacities `-1`, `0`, and max+1,
  accepted default and max, nil/zero `Capacity` and `LoadFactor`, zero-value
  lazy init via both Set and Clear, exact 1→2→4 and 3→6 growth,
  overwrite without growth, clear/clone capacity, and the pure max clamp
  helper. They force three one-byte keys into bucket 3 at capacity four and
  delete head, middle and tail independently. This tests selected-chain
  behavior but is not an end-to-end million-entry saturation test.
- Ownership tests mutate caller and returned key bytes, check sorted raw
  order with NUL/0xFF, clone independence and shallow generic values. Nil
  receiver query/Clone and mutation-panic compatibility are characterized.
- Native `FuzzSeparateChainingHashMapStateModel` replays arbitrary byte
  histories of at most 64 commands; longer inputs return without an assertion.
- A separate external Go module uses local replaces for the new module, the
  existing adapter and DT17 hash-functions. It compares directed public
  Set/Delete/Entries behavior, capacity and ownership against the adapter
  under `go test -race`. It is not an exhaustive cross-implementation proof.

No SAT solving or unbounded correctness proof is claimed. There is no paired
benchmark, cache measurement, hosted CI or registry publication claim.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
model/capacity/collision tests and the external race-enabled consumer passed.
The exact package BUILD passed vet, race-enabled tests at 98.9% statement
coverage, build, and 3,000 count-bounded native fuzz executions.
`cmp BUILD BUILD_windows` confirms command-order parity; BUILD_windows has not
been run on Windows. After widening the sparse task clone to include all
package/program BUILD inputs, the repository `sync-boundary --check` passed
without generated file changes. Independent exact-tree correctness and
CI-S19 security review are recorded by the finishing commit trailer.
