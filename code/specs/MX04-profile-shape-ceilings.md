# MX04 — Profile shape ceilings during placement

The [runtime planner](MX04-compute-runtime.md) treats an executor's
`max_tensor_rank` and `max_dim` profile fields as inclusive capability
limits. For each compute operation, the limits apply to every operand
tensor and the result tensor. An executor admits a tensor only when its
rank is at most `max_tensor_rank` and every dimension is at most
`max_dim`. A scalar has rank zero and no dimensions to compare.

Shape admission precedes cost comparisons. An executor rejected by
shape is unavailable to both the per-operation and uniform placement
paths, even when its cost would be lowest. The healthy CPU fallback
retains its existing treatment of the coarse operation and dtype masks
and must satisfy its registered shape limits. If the operation has no
remaining candidate and CPU cannot take it, planning returns
`NoCapableExecutor` with the offending operation index.

The existing dtype comparison still uses the operation's result dtype.
This allows mixed-type signatures such as a cast to be considered under
their established capability rules. The new shape checks do not add
dtype requirements for the source operands. This change does not alter
backend profiles, wire formats, runtime transfer policy, or the input
MatrixIR graph.
