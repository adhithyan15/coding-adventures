# MX02 — Diagnostics for a placed graph

`ComputeGraph::placement_score` returns structured diagnostics for one
already placed graph. The analysis reads the graph and its existing
`OpTiming.estimated_ns` annotations. It makes no placement decision and
performs no executor requests. A caller can compare scores for plans from
the existing runtime or from an explicit ComputeIR schedule.

## Logical buffer residency

Charge initial inputs and literal copies before the first operation.
Charge each allocation by the given byte extent, using the pair of
executor ID and buffer ID as its identity. Multiple ingress references
to the same residency share one allocation and must agree on its extent.
The per-executor record reports initial, peak and final live bytes. The
first operation that raises a peak is recorded by index. A peak already
reached at ingress has no operation index.

A transfer uses its current source allocation and a live destination
allocation. Record its payload bytes once, including on repeated moves,
and group by ordered source and destination executor IDs. Transfer can
change the location of a logical tensor. Source storage remains live
until an explicit free. Returning an output creates no new allocation
in the score.

The score checks tensor byte arithmetic, ingress metadata, and allocation
extents used by compute and transfer. Use checked sums for memory, copy
payloads, and cost. Structural validation and arithmetic failures return
typed errors.

## Timing estimates

The score exposes one optional estimate per operation. Compute and
Transfer carry their existing estimate, including numeric zero. Alloc
and Free carry no estimate. The serial estimate is the checked sum of
annotated work in schedule order. A plan with no annotated work has no
serial or critical-path estimate. Neither estimate measures actual time.

The critical path follows data dependencies. Ingress values are ready
before operations begin. A compute node depends on the latest producer
of each input's current residency. A transfer depends on the producer
of its source and produces a new ready value at its destination. A
freed and reallocated residency starts uninitialized. An operation's
completion is its estimate plus the maximum completion of its data
predecessors. Report the longest such path among all annotated work,
with ties settled by the earlier operation index, and retain its
ComputeIR operation indices in path order.

This is an optimistic dependency bound using the available annotations.
It omits executor and link contention, physical buffer reuse hazards,
initial uploads and final downloads without explicit transfer nodes,
and operations such as allocation that have no estimate. The memory
totals describe the explicit serial buffer schedule. Runtime allocator
overhead, scratch, transport staging, and concurrent work need separate
measurement.
