# MX04 — Validate placed Compute observation spans

A caller retaining a placed `ComputeGraph` can validate the identities in a
second party's observation report with `graph.validate_observation_spans`.
Pass the exact plan used for observation, an `ObservationCoverage` mode and a
slice of `PlacedObservation` records. Plan binding compares the complete
placed graph by value, including constants, tensor declarations, executor
assignments and planner estimates. Both references can point to the same
plan. ComputeIR applies its existing placed graph validator before accepting
records.

| Record | Ownership |
| --- | --- |
| `Packet` | One nonempty, ordered list of placed Compute indices on the named executor and a declared completed, failed, or discarded disposition. |
| `HostOnly` | One placed Compute index on the named executor. |
| `Skipped` | One placed Compute index on the named executor. |

Each record owns only the indices it lists. Those indices must exist, refer to
`PlacedOp::Compute`, match the declared executor and belong to exactly one
record in this report. `HostOnly` and `Skipped` describe the caller's declared
execution records. ComputeIR cannot derive those labels from operation shape or
prove they describe native behavior.

For validation, list records by ascending first placed index regardless of
when their observations arrived. Packet members are strictly increasing.
Allocations, transfers, releases, host-only work and skipped Compute can fall
between a packet's members. Packet envelopes on one executor must be disjoint
and ordered. Packet envelopes on distinct executors may interleave when they
own disjoint indices. This is canonical placement order. The report does not
express the chronology of completions or a hardware concurrency schedule.

`Complete` covers every Compute step with a single owner and admits only
completed packets. `Diagnostic` accepts subsets and both failed and discarded
packets, with the same checks on every listed owner. An empty graph, or a graph
with no Compute steps, has empty complete coverage. A completed packet may be
missing a usable timestamp. Use the caller's separate outcome and sample
checks before treating a structurally complete trace as calibration evidence.

The API borrows the plan and indices. It has no timing values, native handles,
observer callbacks or external service needs. It validates observation
structure independently of any ranking or forecasting. Existing ComputeIR
wire data and executor timing replies retain their current format.
