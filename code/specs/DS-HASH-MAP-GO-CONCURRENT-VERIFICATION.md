# DS-HASH-MAP-GO-CONCURRENT verification

## Source boundary and contract

- Source parent: durable snapshot-cursor branch
  `c0544f884b026cf47f72245b5db8ad517b3d406e`. Live main advanced
  from `ad468c17529515a5e90a13441a560a0c92f3eb51` to
  `1b1e086ed5e131bf929279236c19b9be4d7305e4`, then to as-of main
  `2b3bf1bdb36293076a3d40f22691b62b893263a6`, with no overlap in the
  adapter, external consumer, new module, concurrent profile, receipt or
  backlog across either advance.
- The new Go 1.26 module wraps the existing adapter with `sync.RWMutex`.
  Write operations lock exclusively; queries, Clone and snapshot creation
  hold the read lock. The adapter's key-copy/nil/zero semantics are retained.
  Entries, Keys, Clone and Iterator detach key bytes; V is shallow. Cursor
  Next is separate from the map lock and is not safe to call concurrently
  on the same cursor. Input keys and referenced V values need caller-side
  synchronization.

## Bounded verification

- A raw byte-key association list models serial behavior independently of
  the adapter. The concurrent test covers four initial states and all
  `9 × 9` pairs drawn from set/delete/get on two keys, Size, Entries and
  Iterator: 324 two-operation histories. Atomic invocation/completion
  stamps restrict acceptable orders to those respecting observed real-time
  precedence. Return values and final state must match at least one serial
  order. This bounded check is not a general linearizability proof.
- A channel-handshaked writer/reader test pins insert, cursor capture,
  overwrite, insertion, clear, and post-clear drain order. A separate
  concurrent writer/reader stress test checks sorted snapshots and a
  deterministic final set under the race detector. Directed controls cover
  nil/zero semantics, input/returned key ownership, Clone lock/state
  independence and shallow pointer values.
- The external consumer in `hash-map-variants-bench` imports the module via
  local replacement, runs race-enabled readers and writers, compares final
  state with the existing adapter, and checks captured cursor and Clone
  after Clear. It does not time the synchronized wrapper.
- A replayable byte fuzz driver caps input at 64 bytes and compares each
  serial operation/prefix to the association-list model. Native fuzz gate:
  3,000 executions. SAT solving and a local benchmark are not useful for
  this wrapper contract; no lock-free or speed claim is made.
- Pinned Go1.26.1 exact new-module and external-consumer BUILD scripts run
  vet, race tests, build and their existing/new bounded fuzz lanes as
  applicable. `BUILD_windows` command order and repository
  `sync-boundary --check` are checked; no Windows runtime is claimed.

## Release checks

- Independent correctness and CI-S19 security review apply to the exact
  staged tree. The finishing commit records that tree in its
  `Security-Review` trailer. No PR or hosted CI run is claimed.
