# Bounded native F32 causal dilated Conv1D

Rust `neural-graph-vm::causal_conv1d` lowers a frozen temporal affine
layer to MatrixIR. It uses left-zero padding, stride one and no activation.
Every request has an explicit batch size `B` and step count `T`.
A layer has input channels `I`, output channels `O`, taps `K`
and dilation `D`.

## Typed boundary

`build_causal_conv1d_graph(batch, steps, parameters)` accepts
`1 ≤ B ≤ 256`, `1 ≤ T ≤ 32`, and `1 ≤ I,O,K,D ≤ 8`.
Weights are a contiguous F32 slice of length `K*I*O`. Index
`(k*I + i)*O + o` is the weight from source channel `i` to
destination channel `o` at tap `k`; tap zero is the oldest and tap
`K-1` is current. The bias slice has length `O`. Every supplied
weight and bias, including taps outside the sequence, must be finite
in [−32, 32].

`encode_causal_conv1d_inputs(batch, steps, input_channels, samples)`
accepts contiguous row-major `[B,T,I]` data of length `B*T*I`, with
every sample finite in [−32, 32]. Index `(row*T+t)*I+i` becomes input
element `row*I+i` in chronological port `t`, encoded as little-endian
F32. The result has one `[B,I]` input ID and one `[B,O]` output ID
per timestep in chronological order. Callers supplying raw bytes are
responsible for the input domain. The builder owns its constant bytes.
Both functions reject invalid dimensions and lengths before building
a graph or encoding bytes. They select no execution device and issue
no executor requests.

## Arithmetic and causality

For each row and time, begin with the bias. Visit taps from oldest
to current, and for tap `k` add the F32 matrix product of its channel
weights and sample `x[t-(K-1-k)*D]`. Skip taps whose source time is
negative. A term therefore depends on a single row and a source time
no later than the output time. A skip emits no arithmetic and reads
no sample. Within each tap the rank-two MatMul reduces over the source
channels. F32 operation order across taps is fixed; comparisons
across backends allow their numerical differences within MatMul.
The mathematical magnitude of a result is at most 65,568.

All inputs are declared before operators. The lowering materializes each
reachable weight matrix once and one batched bias matrix. Its operations
are Const, MatMul and Add; no reshape, data-dependent masking, device
selection or copying between devices is part of the lowering.

## Static resource ceilings

Let `R=1+min(K-1,(T-1)/D)` be reachable taps and
`A=sum(t=0..T-1, 1+min(K-1,t/D))` be emitted tap products.
The graph emits exactly `R+1+2*A` operations, with at most 465
operations and 228 tap products. MatMuls take `A*B*I*O` multiply-
accumulate terms, at most 3,735,552. Logical storage is
`4*(T*B*I+2*R*I*O+2*B*O+2*A*B*O)` bytes, at most 4,018,176.
The ledger counts input and intermediate tensor descriptors and both
the literal and produced descriptors for each Const. Each tensor
is rank two with at most 8,192 bytes. These limits follow directly
from dimension validation before any shape products.
