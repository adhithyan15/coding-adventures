# NN Native Batched Causal Attention

The Rust neural graph VM lowers bounded scaled dot-product causal attention to
F32 MatrixIR. It combines caller-supplied queries, keys, and values into a
context for each query. Batch members execute independently on the same
caller-selected CPU or Metal executor.

## Interface

`neural_graph_vm::causal_attention` exports `CausalAttentionShape`,
`build_batched_causal_attention`, and `encode_batched_causal_attention_inputs`.
The graph binds three contiguous, row-major F32 inputs in query, key, value
order, with shapes `[B,T,Dk]`, `[B,T,Dk]`, and `[B,T,Dv]`. The context
output has shape `[B,T,Dv]`.

Batch size `B` is 1–8, sequence size `T` is 1–32, and key and value feature
widths `Dk` and `Dv` are independently 1–16. There is one compile-time valid
length per batch member. A length may range from 0 through `T`, inclusive.
A zero length produces a wholly zero context, independently of other members.

The encoder checks the declared shape, exact input lengths, and finite
F32 values in [−32, 32]. It returns three little-endian byte vectors in graph
input order. Direct graph consumers must enforce the same numeric and length
bounds.

## Opt-in probability output

`build_batched_causal_attention_with_probabilities` exposes the
normalized probabilities already used by the context contraction.
The returned descriptor names the `probabilities` tensor alongside
the existing forward graph and its query, key, value, and context
bindings. Its output order is context followed by probabilities.
The default builder continues to return context alone with the same
graph and binding order.

The probability output is row-major F32 `[B,T,T]`. Index
`(batch*T + query)*T + key` identifies the weight used for that value.
An eligible query has a nonnegative probability row whose weights
sum to one within native F32 tolerance. Masked keys and wholly
padded queries have bitwise positive-zero probabilities. Probability
readback uses the existing validated input dimensions, finite value
domain, causal mask, and stable normalization.

The additional output aliases an existing tensor. It changes no
operation or tensor descriptor and adds at most 32 KiB of graph
readback. A caller requesting both outputs accepts them together
after successful dispatch and both valid readbacks. The builder
describes output bindings; the execution caller controls readback
and error handling.

## Causal computation

Reshape and broadcast both query and key inputs into
`[batch,query,key,Dk]`, multiply, and sum the feature axis. Preserve the batch
coordinate through every reshape, broadcast, and reduction. Divide the
resulting scores by the square root of `Dk`.

A key contributes only if the query index is below its batch member's valid
length and the key index is no larger than the query index. Both conditions
also imply that the key is below the valid length. A finite unscaled
query–key dot product has magnitude at most 16,384. Multiply scores by a
zero-or-one eligibility mask and add −32,768 at excluded positions before
taking the maximum along the key axis. In each valid query, an eligible value
supplies the maximum. Subtract the maximum, exponentiate, and multiply by
the eligibility mask again. Divide by the sum along the key axis with a
floor of 1. The row maximum contributes exactly 1 in a valid query. An
entirely excluded query has zero numerator and a denominator of 1. This
arithmetic does not rely on exponent underflow to exclude a key.

Broadcast values into `[batch,query,key,Dv]`. Excluded values are replaced
with exactly +1 via `value * 0 + 1`, so an excluded coefficient always
contributes +0 regardless of the original value sign. Eligible values pass
through. Multiply by the broadcast attention weights and sum along the key
axis only. Padded queries return bitwise positive zero. Native backend
rounding is verified against a tolerance for eligible results.

## Bounds and qualification

The graph uses rank at most four and single-axis reductions. It emits 37
operators. The score and context contractions use at most 262,144
pair-feature products. Value isolation adds at most 131,072 products.
Let `R = B*T` and
`P = B*T*T`. Across all logical tensor descriptors, including both
descriptors for each constant and all temporaries, the F32 element count is

```text
P*(3*Dk+7*Dv+20) + R*(4*Dk+3*Dv+4) + 4
```

The fixed shape limits give less than 6 MiB of logical tensor storage and
at most 512 KiB in an individual tensor. These bounds describe the graph's
logical sizes; execution time and resident memory depend on the backend.

Qualification uses an independently implemented F64 reference, malformed and
boundary cases, bitwise suffix and cross-batch controls, and separately
placed CPU and Metal execution of an owned numerical fixture.
