# NN Native Embedding Adjoints

The Rust neural graph VM builds a dense F32 embedding adjoint from existing
MatrixIR operations. The caller supplies upstream feature gradients and token
IDs, selects the executor, and owns gradient averaging and optimizer updates.

## Shapes and row order

The portable profile covers every combination of batch size 1–8, sequence
length 1–3, vocabulary size 1–8, and feature width 1–4. A batch and sequence
flatten to `R = B × T` with example-major, chronological rows. All bindings
hold contiguous little-endian F32 words.

| Binding | Shape | Meaning |
| --- | --- | --- |
| `token_one_hot` | `[R,V]` | One positive `1.0` per row, with positive `0.0` in all other columns |
| `feature_adjoints` | `[R,D]` | Upstream gradients ordered by example, position, and channel |
| `token_adjoints` | `[V,D]` | Sum of all upstream rows with each token ID |
| `position_adjoints` | `[B,T,D]` | Upstream words in their original order, grouped by example and position |

The token result is `transpose(token_one_hot) × feature_adjoints`. Repeated
IDs contribute once per occurrence. A reshape gives the positional result its
rank-three binding. The positional rows can be summed across examples by a
caller training a shared position table. The returned token gradient is an
unaveraged sum.

## Input and output admission

`EmbeddingAdjointShape::new` checks the four extents. The graph builder binds
the inputs and outputs in table order. `encode_embedding_adjoint_inputs` checks
exact input counts, token IDs below the vocabulary size, and finite upstream
values in `[-64,64]` before allocating the encoded buffers. Direct graph
consumers enforce the same one-hot and numerical domains.

There are at most 24 additions of inputs of magnitude at most 64 per token
coordinate. Every such sum therefore has magnitude at most 1536. One-hot
multiplication by zero or one introduces no new magnitude. The token result
uses the selected executor's F32 accumulation behavior. Positional words
preserve input bits, including signed zero and subnormal values.

The input object's `decode_outputs` checks both output lengths, every token
word's finite range, and exact agreement between the positional output and its
original upstream bytes. It returns both results together after those checks
succeed. An executor caller owns dispatch, download, and cleanup and can
retry identical inputs on the selected device after a failure.

## Acceptance

Exercise the full portable shape profile on CPU and Apple Metal. Compare
scatter sums with independent reference accumulation and test repeated and
unused IDs. Check out-of-domain inputs before transport, a malformed second
readback, a changed finite positional word, cleanup, and exact retry.
