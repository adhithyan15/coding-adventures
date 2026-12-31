# Native tiny decoder batches

The Rust MatrixIR decoder accepts four or sixteen independent examples
in a single graph. The feature input is contiguous F32
`[batch, 3, 4]` in batch, chronological token, then feature order.
The output is F32 `[batch, 3, 3]` in the same batch and token order.
The caller operates the selected executor and provides the features.
Token embeddings and any vocabulary belong to the caller's graph.

## Interface and bounds

`TinyDecoderBatchSize::Four` and `TinyDecoderBatchSize::Sixteen`
select the only admitted batch widths. `build_tiny_decoder_batch_graph`
returns the existing `TinyDecoderGraph` named bindings and an owned
graph. It uses the same [121-word fixed parameter order](NN-native-tiny-decoder.md)
and finite magnitude limit 4 as the single-example builder. The
single-example constructor retains its existing graph bytes and
argument and result shapes.

`encode_tiny_decoder_batch_input` accepts a slice of 12-word feature
arrays with exactly the selected example count. It checks the count
and all features against the original finite magnitude limit 2. Success
returns one little-endian F32 payload and preserves signed zeros.
A count or feature error returns no partial payload. Callers that
provide bytes directly must enforce the same feature bounds.

The batch graph uses at most 100 operators. The largest tensor at width
16 has 576 F32 elements. Total logical storage, counting tensor
descriptors' payload sizes and literal bytes, is at most 96 KiB.
Rank-two affine matrix products use 276 multiply-add terms per example.
The score and value contractions multiply 18 and 36 pairs per example,
respectively. This scope covers center-shifted causal attention, two
row-local post-normalizers, the original FFN and the final logits.

## Example and causal isolation

The graph flattens batch and chronological token axes only for
independent affine projections and row-wise normalization. It
contracts queries and keys in a `[batch,query,key,feature]` grid over
the last axis. The value grid retains the same first three axes and
reduces only the key axis. Keys from a different batch position cannot
contribute to a query's logits.

The same lower-triangular mask and finite −4096 sentinel of the original
decoder exclude future scores from the row maximum. A second mask
makes future weights exactly +0. Future value lanes are replaced with
+1 before weighting, so their contributions are +0 for either sign of a
future value. Row-local normalization keeps epsilon 0.125.

The selected CPU and Metal backends may differ in binary32 rounding.
Test every width against single-example execution and an independent
binary64 reference, compare unaffected examples and causal prefixes
bitwise, and exercise a shape-valid key permutation that mixes examples.
The graph builder and encoder require no native resources or execution
dependency.
