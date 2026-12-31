# MX01 — Logical value liveness

`matrix_ir::Graph::logical_liveness` is an opt-in, in-memory analysis of
one graph in its declared operation order. It returns the logical extent of
ingress, the first peak cut and its extent, the distinct retained output
extent, and an ordered vector with one working-set extent per operation.

## Admitted graphs

Version one covers literal-free MatrixIR. Refuse any nonempty literal table
or `Const` operation before the existing graph validator runs. Require
distinct input IDs and exact copies of their canonical tensor descriptors.
The existing semantic and topological validator still applies. Within this
analysis each operation must produce a fresh tensor ID. Refuse reuse of an
input ID or an earlier operation result. Accepted input IDs can occur at
any position in the tensor table and the caller's input order is preserved.
Fresh result IDs need not increase numerically. An unreferenced descriptor
does not define a value. Forwarded inputs and repeated output slots remain
legal.

## Cuts and logical bytes

- The ingress cut includes every declared input, including unused inputs.
  Retire ingress values with no later uses or output retention before the
  first operation.
- The cut during operation `i` includes the still-live values plus that
  operation's fresh result. An operand remains live through its final use,
  including during the operation that produces the result. Afterward,
  retire final-use operands and any result with no future use or output
  retention.
- A value named by any output slot is retained through exit. Repeated
  output slots contribute their logical bytes once.
- The working-set extent for operation `i` is the sum of its distinct
  operands and its result. Multiple ports, including repeated Concat
  operands, contribute the same value to this extent once.
- Choose the earliest cut at equal byte totals. Ingress is first, followed
  by the operations in declared order. An empty graph reports a zero-byte
  peak at ingress.

A value's extent is its checked MatrixIR shape byte size for its dtype.
Every extent and sum must fit in `u64`. Report typed errors for overflow at
ingress or an operation cut and for unrepresentable individual extents.
Zero-byte values participate in identity and definition checks.

The accounting traversal is linear in the number of tensor declarations,
ports, operations, operand references, and shape dimensions of defined
values, in addition to the existing validation. It uses scratch state
indexed by tensor ID and returns one entry per operation.

These totals describe one logical copy of each immutable value. Physical
allocation, aliasing or in-place kernels, copies and transfers, scratch
space, asynchronous scheduling, and placement feasibility belong to the
consumer. The analysis never alters the graph, wire form, or ordinary
validation behavior.
