# MX03 — Metal Slice and Concat

The Metal executor supports MatrixIR Slice and Concat for F32 tensors
with one to four axes. Both operations preserve every bit, including
zero signs, subnormal numbers, infinities, and NaN payloads. They move
tensor values by indexing device buffers without converting the values.

A Slice uses its declared axis and half-open start and end indices.
A positive step selects successive values inside that range. Concat
appends the ordered operands along one axis and requires the other
extents to agree. Empty output requires no kernel. An empty Concat
operand contributes no values and leaves the other operands in order.

The executor validates the geometry, distinct output residency, and
buffer extents before a movement command starts. Offsets and element
counts are checked against the existing Metal tensor size limit. Each
invocation copies one F32 storage word. Slice uses the source-axis
extent and stride to find its word. Concat maps each source to a
separate section of the output axis. Empty axes cannot reach a
division in a kernel. The native allocation uses one backing byte for
a logical zero-byte buffer. Readback and writes use the logical extent.
Each nonempty destination region is written exactly once. Each section
counts as one retained Metal compute pass. The executor first validates
the full operation, then streams the admitted sections into the existing
command batch limit.

These operations use the normal Metal queue and executor protocol.
The runtime can combine Slice, Concat, and MatMul to lower a causal
convolution across time as a small number of tensor operations,
including the left padding of intermediate feature tensors.

Conformance covers all supported ranks and axes, positive steps,
empty extents, malformed geometry, mismatched residency, and bit
patterns that change under floating-point arithmetic. An injected
dispatch boundary verifies that a rejected movement reaches no
kernel. Native tests compare a chain of Slice and Concat with an
independent row-major reference.
