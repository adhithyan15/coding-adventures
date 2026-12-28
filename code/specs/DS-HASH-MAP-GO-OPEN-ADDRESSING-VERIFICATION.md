# Go open-addressing HashMap verification

## Source and contract

The new Go 1.26 module `code/packages/go/open-addressing-hash-map` is stacked
on reviewed durable chaining
`warehouse/go-hashmap-separate-chaining@f039d466e158364f341d3ac4ad75ed075145620b`.
Main was `1e55e8dd74f7dbaca595942dbc2f688bf70d4f05` at selection. The
adapter/chaining modules are not edited. DT17 `hash-functions.Fnv1a32` is an
explicit dependency; no built-in map stores OA entries.
Main advanced to `b8e7afb3ad80a6f518ae0f425c821331034708bf` at the
final as-of check through Safex and root README/landing changes. The advance
is disjoint from this module, adapter, chaining, DT17, backlog and this
item's spec/receipt paths.

The profile accepts initial capacities 1..`1<<20`, modulo home slots and
linear probes. It searches for an existing key before growth/compaction;
distinct inserts grow on prospective live load >3/4 below the limit, reuse
earliest tombstones, and compact at same capacity when tombstones occupy at
least half the slots. A private limited-capacity constructor tests true
full-table behavior without allocating a million entries. At the max, a new
key in an all-occupied table returns `ErrTableFull` unchanged while overwrite
works. Nil Set is a checked error and nil Clear a no-op, deliberately
different from adapter/chaining nil panics.

## Independent bounded evidence

- A raw-byte association-list oracle uses neither hash values nor production
  slots. All 8-action **mutation** histories of length 0..5 comprise 37,449
  histories and 181,896 non-empty prefixes; each prefix checks Get/Has/Size
  and sorted copied Keys/Entries. Nil/empty aliases, ASCII/binary keys,
  overwrites, deletes and Clear occur in the alphabet.
- Fixed seed `0x18A5E` drives 512 deterministic 64-byte histories (32,768
  command prefixes). The replay driver starts with two slots, checks
  independently modeled prospective-live-load growth and LoadFactor, and
  includes Get, Clone mutation, Clear, binary-key Delete and returned-key
  mutation. It does not model physical tombstone layout; directed tests do.
- Directed tests use colliding one-byte keys at capacity four to exercise
  wraparound, lookup across tombstones, head/middle/tail Delete, first
  tombstone reuse, overwrite beyond a tombstone without growth/compaction,
  same-cap compaction at two tombstones, and cleared key/value references.
  Private capacity-four limit tests full-table rejection with unchanged
  public state, overwrite at full capacity, and post-delete recovery.
- Constructor/boundary controls check invalid -1/0/max+1, accepted max,
  capacity-one first-insert growth, 2→4 and 3→6 transitions, zero-value and
  nil API behavior, sorted copied snapshots and Clone independence. These
  include max-clamp helper evidence but not an end-to-end million-entry run.
- Native `FuzzOpenAddressingHashMapStateModel` replays arbitrary byte
  histories of at most 64 commands; longer inputs return without assertion.
- A separate external Go module with explicit local replacements for OA,
  chaining, the adapter and DT17 compares a directed public operation trace
  under `go test -race`. This is not exhaustive three-way parity evidence.

No SAT solving or unbounded proof is claimed. There is no paired benchmark,
cache measurement, hosted CI or registry publication claim.

## Local gates

Official Go 1.26.1 was provisioned task-locally in `/dev/shm`. Focused
tests and the external race-enabled consumer passed. The exact package
BUILD passed vet, race-enabled tests at 95.9% statement coverage, build,
and 3,000 native fuzz executions. `cmp BUILD BUILD_windows` confirms command
order, though BUILD_windows has not run on Windows. With all package/program
BUILD inputs present in the task clone, repository `sync-boundary --check`
passed without generated file changes. Independent exact-tree correctness
and CI-S19 security review are recorded by the finishing commit trailer.
