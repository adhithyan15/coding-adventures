# MX02 — Measured contention forecast

`ComputeGraph::contention_forecast` models one already placed graph. The
caller supplies the exact plan that was observed, measured Compute durations
by operation index, a mapping from directed transfer routes to resource
groups, and a bandwidth and per-copy launch cost for each group. The forecast
uses ordinary placement diagnostics to validate the plan and keeps the wire,
annotations, and placement decisions intact.

## Timing coverage

The observed plan must equal the placed graph, including operation indexes,
residencies and annotations. Every Compute operation has exactly one measured
duration. An explicit measured zero is valid. Omitted and explicitly
unmeasured durations are distinguished. A record for Alloc, Free, Transfer
or an unknown index is invalid.

A route is an ordered pair of source and destination executor IDs. Each route
used by the graph belongs to exactly one group. Allocate and Free have no
service duration in this model. Every explicit Transfer is modeled, including
explicit initial, result, zero-payload, and repeated copies. A shared endpoint
alone does not put two routes in the same group. Unused routes or group
calibrations, missing routes or calibrations, and zero bandwidth give typed
errors.

For a Transfer with a payload of `bytes`, use

```text
transfer_ns = launch_ns + ceil(bytes * 1_000_000_000 / bytes_per_second)
```

The launch duration is paid per event even for an empty payload. The payload
is the explicit graph extent, counted once per copy. The caller calibrates
this payload service model for the route's actual data path. Integers use
wide intermediate arithmetic. Unrepresentable durations and per-resource
sums are typed errors.

## Conditional floor

Use these same measured Compute and modeled Transfer durations for all three
components:

- The data critical path follows the latest value at each physical
  residency. A transfer reads the producer at its source and writes its
  destination. Both copies have distinct locations. Ingress and embedded
  literal data have no timed producer. A materializing Const is timed as a
  Compute operation. Free ends a buffer's ready state.
- Each executor has one serialized Compute stream. Sum its Compute durations
  regardless of data independence.
- Each caller-defined transfer group has one serialized copy stream. Sum the
  durations of all explicit copies assigned to it, including opposite
  directions when the caller places them in the same group.

The estimate is the maximum of the critical path and every used stream's
total work. Report all tied components in stable order, with the dependency
path first, then executor and group IDs in ascending order. A graph with no
timed events has no floor. A timed graph may have a floor of zero.

This is a conditional scheduling floor. It assumes these durations and
serialized streams, and permits independent streams to overlap. It omits
unexpressed work, shared-resource effects between streams, and scheduler gaps.
The forecast does not measure, execute, reserve resources, or predict actual
elapsed time. Working storage follows the plan's dependency records and
provided timing data without copying tensor payloads.
