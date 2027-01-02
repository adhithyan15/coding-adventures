# Bounded depthwise Conv2D lowering to MatrixIR

`neural_graph_vm::depthwise_conv2d::build_depthwise_conv2d` builds a
validated MatrixIR graph for a valid, depth-multiplier-one F32 forward
pass. Its only input is dense row-major `[N,H,W,C]`. Its only output is
dense row-major `[N,OH,OW,C]`. Frozen weights are row-major `[KH,KW,C]`
and bias is `[C]`. The input extents, kernel extents and strides are
positive. Each kernel extent must fit its input axis.

For one axis with input extent `D`, kernel extent `K` and stride `s`,
`O = (D - K) / s + 1` using integer division. Tap `k` selects the
`O` positions from `k` through `k + (O - 1) * s`, ordered by positive
stride. Its exclusive Slice end is `k + (O - 1) * s + 1` and is at
most `D`. The height Slice for a given `ky` is shared by every `kx`.

The lowered graph broadcasts positive zero to the output shape. For
each tap in ascending `ky`, then `kx`, it emits a width Slice, a
per-channel Const and Broadcast, a Mul, and an Add into the accumulator.
The final Add applies the broadcast bias. Multiplication and addition
are separate F32 operations. The coefficients and bias must be finite.
Dynamic input words and arithmetic overflow follow the executor's F32
semantics. Finite operands can overflow. The lowering defines no
padding, dilation, training update, or cross-channel reduction.

## Admission

Let `T = KH * KW`. Before scanning coefficients or creating graph
nodes, validate geometry and compute these resource counts with checked
arithmetic:

| Resource | Exact count |
|---|---|
| Graph ops | `KH + 5*T + 5` |
| Logical tensor bytes | `I + KH*S + (4*T+3)*O + 2*(T+1)*Cbytes + 8` |
| Product work | `T * numel(output)` |

`I`, `S`, and `O` in the byte formula are the F32 byte sizes of the
input, one height slice `[N,OH,W,C]`, and output. `Cbytes` is the F32
byte size of `[1,1,1,C]`. Each size uses MatrixIR `Shape::byte_size`.
Every Const has both a literal descriptor and a result tensor in the
MatrixIR tensor table. This contributes two channel tensors for each
weight tap and bias, plus two scalar F32 tensors for zero. The formula
includes every tensor table entry. It estimates neither live memory nor
the memory that a backend reserves.

Callers provide inclusive caps for all three resources. The default is
65,536 ops, 256 MiB of logical tensor bytes, and 32 Mi products. A caller
may supply different caps. Tensor IDs and native vector and single-tensor
byte extents must also be representable. Admitted results report the
counts. Refusals distinguish geometry, arithmetic overflow, exceeded
counts, invalid coefficient lengths and nonfinite coefficients.

The graph uses the existing F32 Const, Slice, Broadcast, Mul and Add
ops and the ordinary MatrixIR wire format. Native CPU execution is the
initial qualification target.
