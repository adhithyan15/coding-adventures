# Opt-in OpenCL F32 elementwise Mul

The [OpenCL Add executor](MX-opencl-f32-add.md) also admits local
[MatrixIR](MX01-matrix-ir.md) elementwise multiplication when the
caller explicitly attaches a device that implements `MulDevice`.
`MulDevice` extends the existing `AddDevice` buffer and completion
contract with an equal-shape binary `mul` operation.

`profile()`, `NativeDevice::from_library`, and
`OpenClExecutor::attach` retain their Add-only behavior. A caller
with a `MulDevice` uses `OpenClExecutor::attach_with_mul`. Its
runtime registration and heartbeat advertise precisely F32 Add and
Mul. `NativeMulDevice::from_library` selects the same explicit GPU
and trusted OpenCL library as the Add constructor and returns only
after both kernels compile and their handles have been created. A
driver with a working Add kernel can still use the Add constructor
if enabling Mul fails.

## Admission and execution

Mul uses the Add executor's existing shape, F32, locality, graph and
allocation budgets. Mul operands and output have identical shapes.
Inputs may share a buffer with one another. The result uses a
separate staged buffer of sufficient extent. Validation of the
complete graph precedes driver calls. An unsupported Mul is
reported before allocation, upload, or Add in the graph. Empty
tensors still produce the matching operation timing entry without
launching a kernel.

Mul and Add may appear in the same graph. Their operations retain
placed order, and each receives its own completion event. The
executor publishes all staged outputs only after each event has
successfully completed. A failure drops staged buffers and preserves
the existing allocations and deferred frees. A failed native wait
disables later queue work while allowing release of owned buffers.
Existing named input and output bindings, including output aliases,
use the caller's ordinary MatrixIR representation and transport.

## Binary32 arithmetic

Mul takes little-endian binary32 words and rounds the exact product
once, to nearest with ties to even. An integer kernel reads the raw
words, including subnormal inputs, and writes the result bits.
Multiply-by-zero and rounded underflow use the XOR of operand signs.
Infinity times finite nonzero or infinity yields signed infinity.
NaN operands and zero times infinity yield the canonical quiet NaN
`0x7fc00000`. Finite overflow yields signed infinity.

For a finite nonzero operand, decode an unsigned significand in
`[1, 2^24-1]` and a power of two in `[−149,104]`. The exact unsigned
product occupies 1 through 48 bits. Its highest bit index `top` is
in `[0,47]`; the combined scale is in `[−298,208]`.
Normal results use a right or left shift of `top−23`, in
`[−23,24]`, with round-to-nearest-even on right shifts. A carry from
rounding renormalizes the significand before the overflow check.
Subnormal results round directly into units of `2^−149`. On this
branch, `top + scale ≤ −127`. Therefore any nonnegative unit shift
`scale+149` is at most 22 and the shifted highest bit stays at
most 22. A right shift of 64 or more rounds to zero for a
48-bit product. Rounding at the normal/subnormal boundary can
produce the minimum normal word. Integer calculations preserve
these words on devices that flush subnormal floating-point values.

A conformance graph exposes a named product and two aliased names
for its biased prediction. Replay it on the CPU and selected
OpenCL device with identical input and literal words. Keep separate
numeric controls for subnormal multiplication, normal-boundary
rounding, signed zero, infinity and quiet NaN responses.
