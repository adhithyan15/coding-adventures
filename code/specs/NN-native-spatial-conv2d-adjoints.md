# Native MatrixIR spatial Conv2D adjoints

For [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853),
the Rust neural graph VM lowers the adjoints of one small shared affine
valid convolution into [MatrixIR](MX01-matrix-ir.md). The graph returns
derivatives for the image, kernel, and bias. A caller chooses a native
executor and applies any parameter update separately.

## Scope and bindings

The input geometry is fixed to a 5×5 image, a 2×2 kernel, one input
channel, two output channels, and unit stride. The feature map covers
4×4 positions. Batch size B is in 1–16. F32 input and output channels
are innermost in contiguous row-major NHWC tensors.

`neural_graph_vm::conv2d_adjoints::build_conv2d_adjoints_graph(batch, kernel)`
takes exactly eight finite F32 kernel coefficients in
`[KH,KW,Cin,Cout]` order. The graph owns their packed representation.
The dynamic image `[B,5,5,1]` and output adjoint `[B,4,4,2]` are input
bindings in that order. `encode_conv2d_adjoint_inputs` validates both
payloads before producing their little-endian F32 byte vectors.

Return the three output bindings in order `dX [B,5,5,1]`,
`dK [2,2,1,2]`, and `dBias [2]`. The graph and explicitly named
tensor IDs are exposed, and callers keep or validate the input
constraints when bypassing the encoder. Admitted kernel, image, and
upstream values are finite and in the inclusive interval [−32,32].
The forward bias value is unnecessary for these affine adjoints.

## Lowering

Let the output-position index `p = 4*y+x`, tap `t = 2*dy+dx`,
and image index `i = 5*(y+dy)+x+dx`. The packed constant input
transpose kernel contains `P[2*p+co,i] = kernel[2*t+co]` for
each valid tap and zero elsewhere. Flatten the upstream to `[B,32]`,
multiply by `P [32,25]`, and reshape back to the image. Each
image derivative comes from its own upstream row.

For the kernel adjoint, a second constant has shape `[25,64]`.
Its column `4*p+t` has exactly one nonzero coefficient, a 1 at
input row `i`. Multiply the flattened image `[B,25]` by this
selector to gather `[B,64]` patches. Reshape to `[16*B,4]` and
transpose to `[4,16*B]`. Multiply by the upstream reshaped to
`[16*B,2]` then reshape the result to the kernel layout. This sum
reduces over both spatial locations and all batch members. Sum the
same upstream matrix along axis 0 for the bias adjoint.

This graph needs only F32 `Const`, `Reshape`, `MatMul`,
`Transpose`, and a single-axis `ReduceSum`. It uses 2,528 dense
multiply-add terms per image, including packed zeros. At batch 16,
tensor descriptors account for 11,026 F32 words (44,104 bytes),
including both sides of each constant. The serialized literal values
add 2,400 words (9,600 bytes) for a combined 53,704 logical bytes.
The largest single extent is 256 and the largest tensor fits in 6,400 bytes. Shape and sample
bounds keep every admitted result and operation finite. Floating
results are compared within tolerance across backends.

## Qualification

Cover exact axis, shape, binding, byte order, packing, and resource
checks. Include malformed batches, lengths, and numbers, CPU reference
comparisons, bounded native fuzz, central differences, and dot-product
transpose identities for both image and kernel. Include a witness
where all eight kernel derivatives are nonzero, and replay the full
held-out trained Go 5×5 fixture through real CPU and Metal executors.
Record placement separately from numerical agreement.
