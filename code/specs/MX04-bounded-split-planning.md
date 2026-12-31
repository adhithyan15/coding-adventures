# MX04 — Bounded CPU and accelerator split planning

`matrix_runtime::plan_split` and `Runtime::plan_split` optionally search
for a placement for one MatrixIR graph on the registered host CPU and one
caller-selected accelerator. Both executor IDs must be distinct, registered
and healthy. Both profiles must advertise positive host-to-device and
device-to-host bandwidth. Candidates are qualified against the profiles'
operation masks, F32 masks and throughput, and inclusive operand and
result rank and dimension maxima.

## Workload and bounds

The search admits F32 Add, Neg and MatMul and forwards graph inputs at
CPU ingress. It accepts up to 64 operations, 128 tensor descriptors, 128
inputs, 128 ordered outputs and 512 operand references. Each tensor has
rank at most four and a checked logical extent of at most 16 MiB, the
current native dispatch interoperability ceiling. Snapshot caps separately
limit the sum of live buffers on each executor. Input descriptors must
match the tensor table and occupy the lowest contiguous block of IDs.
Their supplied order is preserved. Each Compute operation must define the
next fresh TensorId in topological order. Graphs
with embedded literals, other operation forms, or more than eight
operations that can run on both executors receive typed errors.

The planner visits at most 256 assignments. Operations that only one
executor supports are fixed. For the other operations, mask bits in
original operation order choose CPU for zero and the accelerator for
one. An operation admitted by neither device receives a typed error.
The ordinary planner also runs once against the same registry. Its
exact result is considered first if all its compute assignments are
eligible for this pair.

## Schedule and score

Each assignment uses the existing ComputeIR emitter in original
topological order. Its allocated buffers, explicit transfers, and last-use
processing determine live logical peaks. Repeated operands can reuse
their current copy. An intervening use on the other executor can cause
the same tensor to cross again. An observable output keeps its ID,
shape and dtype, and refers to its live final residency in the emitted
schedule. A result on an accelerator is exposed there. Host readback
outside the plan has its own cost.

The snapshot supplies inclusive logical byte caps by executor ID. An
omitted member of the pair is unrestricted. Other cap keys are invalid.
Rank eligible plans by the checked sum of emitted Compute and Transfer
estimates. The first plan at a given score wins, including the exact
ordinary result in a tie, followed by ascending assignment masks.
Return the selected plan and its placement score together. Keep the exact
plan to associate later measurements with its event indexes and buffer
residencies. This entry point accepts only the profile estimates already
used by the emitter.

Work is one ordinary planning pass plus up to 256 emission and analysis
passes. In addition to validation, each pass takes expected
`O(T + N + E + E*O)` work for `T` tensors, `N` operations, `E` operand
references and `O` outputs. Last-use processing can scan the ordered
output list. The search keeps only the current candidate and winner,
using `O(T + N + E + O)` plan metadata per retained candidate. The
ordinary pass also depends on the supplied inventory size.

This is an advisory serialized estimate over explicit planned work.
Callers own execution, hardware calibration, physical allocation and
reservation. Existing ordinary planner callers keep their original
algorithm and schedule representation.
