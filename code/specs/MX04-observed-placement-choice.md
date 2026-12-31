# MX04 — Choose among placements using observed costs

Applications can compare a finite set of placements for one MatrixIR workload.
`Runtime::placement_candidate` supplies a candidate from the existing planner
and retains borrowed provenance for the source graph and executor inventory.
Pass executor IDs to exclude them from computation for that candidate. The
runtime keeps the original profiles, IDs and registered health, and ordinary
planning keeps its existing placement behavior. The usual CPU input ingress
still applies when CPU is excluded from computation.

Candidate construction requires consistent ingress metadata and unique
logical tensor definitions before calling the planner. The selector accepts
only these sealed candidates. Every candidate must borrow the same runtime
inventory and have the same complete MatrixIR workload. Equal copies of the
typed graph are allowed. Input and output order, operators, tensor metadata,
and literal bytes all participate in equality.
The application keeps the same physical devices bound to these executor IDs
while observing or using a placement.

## Observations

For each candidate supply the exact observed ComputeIR plan and one duration
for each Compute and Transfer operation, keyed by its index in that plan.
Equality of the full placed plan aligns operation descriptors, assignments,
buffer lifetimes and annotations. Timing records can arrive in any order.
Duplicate or missing indexes, unmeasured entries, and observations on
Alloc or Free are invalid. A measured zero is valid. Callers must translate
ambiguous zero telemetry to an unmeasured entry unless they know it was timed.

The selector accepts the supplied durations as data and makes no clock or
executor requests. The caller is responsible for sample validity, comparable
input and measurement conditions, and observation freshness. The score sums
durations for the explicit serialized Compute and Transfer events with checked
arithmetic. Allocation, release, unstaged input or output movement, and
physical contention have no duration in this sum. An empty timed sequence
sums to zero.

## Budget and choice

`choose_observed_placement` validates all observations even for candidates
that exceed the supplied budget. Use the existing ComputeIR placement score
to check each executor's peak logical live bytes. An absent limit means no
restriction and the exact limit is inclusive. An unknown executor in the limit
map is an error. Admission is advisory per executor ID. Physical allocation,
shared-memory reservation, and staging remain the application's responsibility.

Choose the smallest measured serial sum among the supplied admissible
candidates. For equal sums prefer the earlier candidate in the caller's list.
Return the winning index, measured sum, and existing placement score without
rewriting that score's planner annotations. An empty candidate list, invalid
candidate or observation, overflow, and no fitting candidate have typed
failures. When no candidate fits, report the first candidate's first exceeded
executor in numerical ID order.
