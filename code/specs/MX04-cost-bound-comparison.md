# MX04 — Comparing placement cost bounds

A caller can compare two placements using closed, nonnegative cost intervals
in integer nanoseconds. Both intervals must cover the same workload and
evaluation horizon. A separate nonnegative movement cost accounts for a
single switch to the challenger within that horizon.

## Decision

The incumbent's lower endpoint is its optimistic cost. The challenger's
upper endpoint plus the movement cost is the pessimistic switched cost. The
comparison confirms improvement only if that switched cost is strictly lower
than the optimistic incumbent cost. The strict comparison applies even when
the caller asks for a zero margin.

For a positive saving, the margin test is inclusive:

```text
saving_ns = incumbent.lower_ns - (challenger.upper_ns + movement_ns)
saving_ns * 10,000 >= incumbent.lower_ns * minimum_improvement_basis_points
```

The test is conditional on the caller's bounds. When those bounds hold,
every pair of costs within the supplied intervals satisfies a confirmed
comparison. This result can inform a caller's placement decision.

Equality of the adjusted challenger cost and the incumbent's lower endpoint
returns no strict improvement. An incumbent lower endpoint of zero cannot
provide a strict saving. A margin of 10,000 basis points requires a zero
adjusted challenger cost and a positive incumbent lower endpoint.
Arithmetic uses a widened sum and exact widened products. A switched cost
above `u64::MAX` is valid input and cannot be a strict improvement.

## Rust API

The pure `matrix_runtime::cost_bounds::compare_cost_bounds` function takes
an incumbent and challenger `CostInterval { lower_ns, upper_ns }`, a
`movement_ns: u64`, and a `minimum_improvement_basis_points: u16`. Interval
fields use `u64`.

The function checks the incumbent interval, the challenger interval, and the
margin in that order before comparing costs. It returns `InvertedIncumbent`
or `InvertedChallenger` if the respective lower endpoint exceeds the upper
endpoint, or `MarginOutOfRange` if the margin exceeds 10,000 basis points.
Valid inputs return `NoStrictImprovement` when the strict comparison fails,
`InsufficientMargin` when the strict comparison succeeds but the margin
fails, or `ConfirmedImprovement` when both comparisons pass.

This API consumes only the supplied numbers. Existing planner decisions and
placement preference state are outside its scope.
