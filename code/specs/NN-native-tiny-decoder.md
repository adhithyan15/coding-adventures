# NN Native Tiny Decoder

The Rust neural graph VM lowers one frozen causal decoder block to native
F32 MatrixIR. One input is a contiguous row-major `[3,4]` tensor of token
features, ordered from earliest to latest. One `[3,3]` tensor holds the
corresponding logits. The caller selects and operates the executor.

## Frozen inputs and parameters

`neural_graph_vm::tiny_decoder` exports `TinyDecoderParameters` with fixed
array fields, `build_tiny_decoder_graph`, and `encode_tiny_decoder_input`.
All parameter values must be finite with magnitude at most 4.
The encoder verifies finite input features of magnitude at most 2 and returns
48 little-endian bytes. Direct graph consumers must enforce the same feature
bounds before execution. The graph holds its own parameter bytes.

`TinyDecoderParameters::from_flat` maps this fixed 121-word row-major order:

| Words | Shape | Use |
| --- | --- | --- |
| 0–7 | 4×2 | Query projection |
| 8–15 | 4×2 | Key projection |
| 16–31 | 4×4 | Value projection |
| 32–35, 36–39 | 4 each | First normalizer scale, offset |
| 40–63, 64–69 | 4×6, 6 | Feed-forward input projection, bias |
| 70–93, 94–97 | 6×4, 4 | Feed-forward output projection, bias |
| 98–101, 102–105 | 4 each | Second normalizer scale, offset |
| 106–117, 118–120 | 4×3, 3 | Logit projection, bias |

## Causal attention

Project queries and keys to width 2, values to width 4. Scale
`query × transpose(key)` by `1/sqrt(2)`. Each projected query or key channel
has magnitude at most 32, so each score is bounded by 2048 even before scaling.
For query row `i`, a key row `j` is eligible exactly when `j <= i`.

Multiply scores by an eligibility matrix and add −4096 to excluded entries
before the row maximum. Thus excluded scores have the same finite value and
cannot supply the maximum. Subtract the maximum before exponentiation.
Multiply exponentials by eligibility again and divide by the row sum; a floor of
1 guards the denominator and an eligible row maximum always supplies an
exponential of 1. Excluded weights are exactly +0 without depending on
exponential underflow.

Compute the context over the key axis of a `[query,key,value_feature]` tensor.
Broadcast the value rows separately per query. Eligible values pass through;
excluded values become exactly +1 by multiplying by 0 and adding 1.
An excluded weight therefore contributes exactly +0 regardless of the future
value, including its signed-zero representation. Reduce only the key axis.
This avoids combining zero attention weights with signed future inputs.

## Output and fixed limits

Add context to the input and apply a row-wise, population-variance layer
normalization with learned scale and offset and epsilon 0.125. Apply an
affine 4→6 layer, ReLU, and an affine 6→4 layer. Add the result to the first
normalized state and apply a second row-wise normalization. Project
the result from width 4 to 3 with a bias. The logit tensor has no softmax.

Every dimension is fixed at compile time. The graph has at most 96 operators,
at most 25 KiB of logical tensor storage including literal and materialized
constant descriptors, and 294 multiply-add terms across matrix products.
No tensor exceeds 36 F32 elements. Parameter and feature shape/finite limits
keep all graph arithmetic finite for normal CPU and Metal F32 execution.
Floating-point rounding varies across executors; tests compare against an
independent F64 oracle at explicit tolerance. The scope is one sequence and
one head with supplied features and frozen parameters.

Qualification includes a hand-computable asymmetric causal fixture, generated
reference and malformed-input cases, exact suffix perturbation checks, and a
separately placed CPU and Metal replay of the owned trained checkpoint.
