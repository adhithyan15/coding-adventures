# DS-HASH-MAP-GO-CONCURRENT-VARIANTS verification

## Source and contract

- Source parent: durable ownership audit
  `1e1bd25cdffbb601394600e767d593965ef04c91`; selection main was
  `2b3bf1bdb36293076a3d40f22691b62b893263a6`. As-of main
  `5972d850c8682fc2ceee4c4686f9458d217b8d13` advanced only on paths
  disjoint from the new module, external consumer, both backends, DT17,
  contract and backlog.
- One new Go 1.26 module contains separately named chaining and OA wrappers.
  It directly depends on both backends and indirectly on DT17 hash-functions;
  the main module provides local replaces because backend nested replaces
  are not inherited. Existing backend and concurrent-adapter source/APIs
  are unchanged. Importing this module brings both backends.
- Chaining Set remains void and nil chaining Set/Clear panic; OA Set returns
  backend errors, including ErrNilMap for a nil wrapper, and nil OA Clear
  is a no-op. Checked constructors propagate each backend's
  ErrInvalidCapacity. The wrappers preserve backend capacity/load/tombstone
  accessors, zero-value initialization, copied byte keys and shallow V.
  Each method locks internal map state; Iterator captures a sorted snapshot
  while read-locked and Next then traverses detached key bytes. The same
  cursor's Next and referenced V are not synchronized by the wrapper.

## Bounded verification

- An independent raw-byte association-list model checks all 4 initial
  states × 9 × 9 two-operation pairs **for each wrapper**: 324 histories
  per backend, 648 total. Atomic invocation/completion stamps exclude serial
  orders that violate observed real-time precedence; return values and final
  state must match one remaining order. This is finite evidence, not a
  general linearizability proof.
- Directed checks cover nil/zero behavior, checked-capacity errors, key
  ownership, shallow pointer values, Clone/cursor detachment, OA error and
  chaining panic distinctions, capacity accessors and stable exhaustion.
  Channel-handshaked tests capture a cursor before overwrite/Clear and
  drain it afterward. Race-enabled concurrent readers/writers check sorted
  snapshots and a deterministic final set for both wrappers.
- A replayable byte fuzz driver caps input at 64 bytes and compares each
  wrapper with the serial association-list model after every prefix;
  the package BUILD runs 3,000 native fuzz executions. The external
  `hash-map-variants-bench` module imports this module with local replaces,
  runs race-enabled writers/readers for both wrappers and compares final
  state and captured snapshots to the existing adapter.
- Go1.26.1 exact BUILD gates for the new module and external consumer run
  vet, race-tested suites, build and bounded fuzz. Both passed: the new
  module reported 91.0% statement coverage and 3,004 native fuzz
  executions; the consumer reported 100.0% of its own non-test fixture
  statements and 3,015 executions in its existing cursor fuzz lane.
  `BUILD_windows` is
  checked for command order only; no Windows runtime is claimed.
  Repository `sync-boundary --check` checks source-input metadata.
- The OA wrapper returns `backend.Set` errors directly. ErrTableFull is not
  forced in this item because the public backend limit is 1,048,576 slots;
  the backend's own capacity/full-table tests are earlier evidence.
  SAT solving and cache/performance measurement are not useful for this
  wrapper item; no lock-free or hardware claim is made.

## Release checks

- Independent correctness and CI-S19 security review apply to the exact
  staged tree. The warehouse finishing commit records that tree in its
  `Security-Review` trailer. No new PR or hosted CI run is claimed.
