# NN Native Spatial Conv2D

The Rust neural graph VM lowers one frozen valid spatial convolution to F32
MatrixIR. Each batch member receives the same kernel and bias. It returns the
feature map before activation, pooling, or a prediction head. The caller selects
and operates the CPU or Metal executor.

## Shapes and order

`neural_graph_vm::conv2d_forward` exports `Conv2dShape`,
`build_valid_conv2d_graph`, and `encode_conv2d_input`. The graph has one
contiguous row-major `[B,H,W,Cin]` F32 input and one contiguous
`[B,OH,OW,Cout]` F32 output. Input and output channels are the innermost
indices. The filter is a flat F32 slice in `[KH,KW,Cin,Cout]` order,
and the separate bias is indexed by output channel.

`B` is 1–256, `H` and `W` are 1–16, `KH` and `KW` are 1–5, and both
channel counts are 1–8. Each kernel dimension fits within its input dimension.
Vertical stride `Sy` and horizontal stride `Sx` are independently 1 or 2.
The output spatial sizes are

```text
OH = 1 + floor((H - KH) / Sy)
OW = 1 + floor((W - KW) / Sx)
```

An output row `y`, column `x`, and channel `co` is the sum of
`image[b, y*Sy+dy, x*Sx+dx, ci] * kernel[dy,dx,ci,co]` over
all taps, plus `bias[co]`. Taps are applied in the supplied order without
spatial reversal. The valid region discards incomplete trailing windows.
The graph owns packed weights and the bias.

The builder validates all shapes, parameter lengths, and finite parameters
of magnitude at most 32 before allocating the packed matrix. The input
encoder checks the same shape and resource constraints, the exact feature
count, and finite input magnitude at most 32 before returning little-endian
bytes. Direct graph consumers must enforce the same input constraints.

## Lowering and resources

Let `I = H*W*Cin` and `C = OH*OW*Cout`. Flatten each input image to one
row of `[B,I]`. For each output position `(y,x)` and each tap `(dy,dx,ci)`,
copy the kernel's contiguous `Cout` coefficients into the packed matrix
row and column range defined by

```text
row = ((y*Sy+dy)*W + x*Sx+dx)*Cin + ci
column = (y*OW + x)*Cout + co
```

Every other coefficient is zero. A single MatrixIR MatMul produces `[B,C]`.
Reshape directly to NHWC and add the `[1,1,1,Cout]` bias broadcast across
batch and both spatial axes. The direct reshape keeps every tensor extent
at most 2,048, within the native executor profiles.
Processing image rows separately preserves batch independence. Each dense
product stays finite under the stated bounds.

The packed kernel has exactly `I*C` F32 words. This includes spatial zeroes
that the general native MatMul still processes. The arithmetic cost is
`B*I*C` multiply-add terms, capped at 33,554,432. Packing folds a separate
selector and kernel product into one matrix in advance. For the 5×5 input
with a 2×2 kernel, one input channel, and two output channels this uses 800
terms per image; an explicit selector plus kernel uses 1,728.

Count inputs, outputs, temporaries, both sides of each reshape, and both
descriptors for each constant. The seven operators use exactly
`2*B*I + 4*B*C + 2*I*C + 2*Cout` F32 words in the logical graph, capped at
2,097,152 words (8 MiB), inclusive. Every individual tensor consequently
fits within 4 MiB. These bounds are checked before graph allocation and
describe logical graph storage rather than executor resident memory.

Qualification covers an asymmetric hand-computed case, unequal channel counts,
independent strides, exact resource crossings, bounded shape and number faults,
and independent F64 comparison. Native CPU and Metal witnesses replay the same
frozen inputs and verify that a transposed tap ordering changes the result.
