# NN — Lower Rust scalar forward bytecode to MatrixIR columns

The first native matrix consumer for Rust Neural Graph VM forward modules lives
in the existing `neural-graph-vm` library. It receives public bytecode produced
by NN02. MatrixIR can also be authored directly by an idiomatic frontend. This
compiler entry point performs no execution, training, placement, device
acquisition, transfers, or host I/O. The caller supplies the data and selects an
executor. Programme issue [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853)
tracks broader CPU/GPU and language coverage.

## Input, output and representation

`lower_forward_to_matrix_ir(&Module, batch_rows: u32)` accepts exactly one
`CANN` version 0 function of kind `forward`. It returns a validated MatrixIR
graph with ordered named input and output bindings to tensor IDs. Distinct
inputs are ordered by first input-name occurrence and declared before any
MatrixIR operation. Multiple LoadInput instructions with the same input name
refer to that one tensor. Outputs are ordered by StoreOutput occurrence. Names
are unique among output bindings. Different output names can alias the same
tensor; the graph requests each distinct output tensor once, at its first
occurrence.

All dynamic columns have shape `[batch_rows, 1]` and dtype F32. Input row
positions align between columns. Names and lookup identifiers must be nonempty
UTF-8 strings of at most 256 bytes. Operand references resolve to earlier unique
destinations. Edge IDs are unique. Source annotations on instructions and
source adjacency metadata on edges do not participate in lowering.

An F64 module constant or edge weight is rounded to F32. Non-finite F32 values
are refused, including overflow. One literal scalar uses a `[1, 1]` constant
with four little-endian bytes. Broadcast supplies the batch column when
necessary. Equal F32 bit patterns reuse a constant column. Signed zeros remain
distinct. Callers supply finite F32 data, and compare against scalar F64 only
under an explicit workload tolerance.

| Bytecode instruction | MatrixIR action |
| --- | --- |
| LoadInput | bind a caller-supplied column |
| LoadConst, LoadEdgeWeight | one-element literal and optional broadcast |
| Mul | equal-shape elementwise multiply |
| Add | left-associated sum in bytecode operand order |
| Activate none | retain the input tensor |
| Activate relu | elementwise maximum with positive zero |
| Activate tanh | elementwise tanh |
| StoreOutput | bind the named result |

Sigmoid requires a separate precision and clipping contract. Unsupported
activations, malformed operands, missing references, redefined destinations,
duplicate output names and modules without outputs are refused. Optional
semantic fields outside the named operation signature are refused. MatrixIR
builder validation runs before returning the graph.

The entry admits 1–16,384 rows, at most 4,096 instructions and 4,096 edges, and
at most 64 operands in an Add. A conservative prepass caps the potentially
emitted tensors at 8,192 and their aggregate column elements at 8,388,608
before constructing the graph. This is a bound on the produced IR shape,
with executor allocation and scheduling owned by the consumer.

## Acceptance

Test real graph-authored affine, relu and tanh modules, unequal feature
columns, input/output aliases, one-element literal encoding, ordered
positive output binding and malformed-data and budget controls. Compare
known predictions with the existing Rust scalar reference and with actual
native CPU and native Metal F32 execution in a separate hardware witness.
The lowering library has no device dependency. A native Metal witness must
identify the device, observe actual executor operations and verify returned
values. A planner route estimate alone is insufficient evidence of dispatch.
