# Packed native F32 causal dilated Conv1D

The Rust `neural-graph-vm::causal_conv1d` module also provides a
packed lowering of the [causal dilated affine layer](NN-native-causal-dilated-conv1d.md).
It uses the same oldest-to-current tap weights, left padding,
parameters, shape and value admission as the per-timestep layer.

## Typed boundary

`build_packed_causal_conv1d_graph(batch, steps, parameters)` returns
a validated Graph and its sole input and output IDs. The input has
shape `[T*B,I]` and the output `[T*B,O]`, both row-major F32.
Row `t*B+b` represents timestep `t` of example `b`.
`encode_packed_causal_conv1d_inputs(batch, steps, input_channels, samples)`
validates ordinary contiguous row-major `[B,T,I]` input and copies
word `(b*T+t)*I+i` into `(t*B+b)*I+i` in little-endian bytes.
This preserves F32 words, including signed zeros and subnormals.

`append_packed_causal_conv1d(builder, input, batch, steps, parameters)`
appends the same layer to a caller's GraphBuilder and returns its
packed output tensor. The input is an existing tensor from that
builder with the exact F32 input shape above. The caller chooses
which outputs to expose when finishing the larger graph.
Dimension, coefficient and input-descriptor checks precede emission.
The admitted input sample domain is finite [−32, 32], including when
the packed values come from another graph operation.

## Native arithmetic

Broadcast the bias from `[1,O]` to the output shape. Visit reachable
taps from oldest to current. A nonzero lag `L` has displacement
`P=B*L` rows. Slice input rows `[0,T*B-P)`, multiply by the
tap's `[I,O]` weights, and add to the accumulator tail
`[P,T*B)`. Concatenate the untouched accumulator prefix `[0,P)`
with the sum. The prefix therefore retains its exact words before
later taps are applied, including the sign of a zero bias. A source
row `t*B+b` contributes only to row `(t+L)*B+b`, while rows at
times earlier than `L` have no term from that tap. Globally unreachable
taps emit no constant or arithmetic. The current tap uses the whole
input and accumulator with one MatMul and one Add.

The operations are Const, Broadcast, Slice, MatMul, Add and Concat.
The caller selects an executor that supports them. The per-tap
arithmetic order is the same as in the per-timestep layer, subject
to executor rounding within MatMul.

## Static resources

Let `R=1+min(K-1,(T-1)/D)`. A standalone packed layer emits
`7*R-2` operations, at most 54. For each nonzero lag `L=j*D` with
`j=1..R-1`, let `P=B*L`, `S=B*T-P`, and `N=B*T`.
The MatMuls take `B*I*O*sum(j=0..R-1,T-j*D)` multiply-accumulate
terms, at most 3,735,552. Slice, Concat and Broadcast write at most
1,384,448 words in total.

Logical F32 words are
`N*I+2*R*I*O+2*O+3*N*O+sum(j=1..R-1,S*I+(3*S+P+N)*O)`.
This includes both descriptors for each constant. At the admitted
maximum, the graph uses 9,539,648 logical bytes. One tensor holds
at most 262,144 bytes. For a composed graph these limits describe
the contribution of each packed layer, including its input.
