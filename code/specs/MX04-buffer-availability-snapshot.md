# MX04 — Request-boundary buffer availability snapshot

Use `matrix_runtime::availability_snapshot::plan_with_availability_snapshot`
to plan from one complete caller-supplied snapshot. The call receives the
graph, its registry, and the expected opaque observation epoch. It calls an
injected provider once with the required executor IDs in ascending order
and waits for its readings before it enters ordinary memory-admitted
planning. The required roster is all initially healthy compute executors
plus the CPU ingress executor. CPU ingress remains required when CPU
compute is unhealthy or has no registered profile.

Each `BufferAvailabilityReading` supplies an executor ID, its observation
epoch, logical capacity, occupied bytes and reserved bytes. The provider
must capture these figures for the same request boundary. Occupied bytes
cover existing allocations and reserved bytes cover separate commitments
that have yet to consume those allocations. Apply any external headroom
through the supplied capacity or reserved amount. The caller owns the
authority and interpretation of those inputs.

The wrapper requires one reading per requested executor. It rejects an
unrequested ID, a duplicate reading, an epoch mismatch and amounts that
exceed capacity. These checks run in that order for each reading, in the
provider's order. After those checks, the first missing ID in ascending
order fails. Remaining capacity equals capacity minus occupied and reserved
bytes, with an inclusive zero balance. Widened mathematical sums larger
than the capacity are invalid even if an unsigned machine sum would wrap.

A provider failure is returned as `AvailabilityPlanError::Capture` with
the caller's original error. Invalid readings return
`AvailabilityPlanError::Snapshot`. These paths run no placement planner
or execution and trigger no implicit captures or retries. A validated
snapshot enters `plan_with_memory_budget` using a complete cap map. The
ordinary placement heuristic and its typed errors apply, with planning
errors wrapped as `AvailabilityPlanError::Planning`. The planner may try
alternate placements using that same capture.

Epoch equality checks the boundary identifier supplied by the caller. It
does not prove freshness or measurement accuracy, and the wrapper acquires
no allocations or reservations. These are additional logical buffer bytes
available to a plan under the existing memory model. Backend scratch,
allocator overhead, shared pools, and workload changes after capture
require separate accounting and execution-time admission. The existing
raw-cap planning entry remains available.
