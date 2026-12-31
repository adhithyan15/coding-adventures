//! Bounded native F32 scaled dot-product attention over independent batches.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 8;
const MAX_TOKENS: u32 = 32;
const MAX_WIDTH: u32 = 16;
const MAX_INPUT: f32 = 32.0;
const EXCLUDED_SCORE: f32 = -32_768.0;

/// Static dimensions of one batch of causal attention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CausalAttentionShape {
    /// Number of independent sequences, from 1 through 8.
    pub batch: u32,
    /// Number of token slots per sequence, from 1 through 32.
    pub tokens: u32,
    /// Query and key feature width, from 1 through 16.
    pub query_key_width: u32,
    /// Value and context width, from 1 through 16.
    pub value_width: u32,
}

impl CausalAttentionShape {
    fn validate(self) -> Result<(), CausalAttentionError> {
        if (1..=MAX_BATCH).contains(&self.batch)
            && (1..=MAX_TOKENS).contains(&self.tokens)
            && (1..=MAX_WIDTH).contains(&self.query_key_width)
            && (1..=MAX_WIDTH).contains(&self.value_width)
        {
            Ok(())
        } else {
            Err(CausalAttentionError::InvalidShape)
        }
    }
}

/// MatrixIR graph and input/output tensor bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchedCausalAttentionGraph {
    /// Validated graph with owned masks and scale.
    pub graph: Graph,
    /// First F32 input with shape `[batch, tokens, query_key_width]`.
    pub queries: TensorId,
    /// Second F32 input with shape `[batch, tokens, query_key_width]`.
    pub keys: TensorId,
    /// Third F32 input with shape `[batch, tokens, value_width]`.
    pub values: TensorId,
    /// The context output with shape `[batch, tokens, value_width]`.
    pub contexts: TensorId,
}

/// Native causal attention with the existing probabilities exposed for readback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchedCausalAttentionWithProbabilitiesGraph {
    /// Input bindings and the graph whose outputs are context, then probabilities.
    pub forward: BatchedCausalAttentionGraph,
    /// Row-major F32 `[batch, query, key]` probabilities used to form the context.
    pub probabilities: TensorId,
}

/// Invalid shape, mask, input, or generated graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CausalAttentionError {
    /// A dimension is outside the supported positive range.
    InvalidShape,
    /// There is not one length per sequence or a length exceeds the token count.
    InvalidValidLengths,
    /// A flat input has a different length from the shape's element count.
    InputLength,
    /// An input feature is nonfinite or has magnitude greater than 32.
    InputValue,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for CausalAttentionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => {
                f.write_str("attention shape requires batches 1–8, tokens 1–32, and widths 1–16")
            }
            Self::InvalidValidLengths => f.write_str(
                "provide one valid length from zero through the token count per sequence",
            ),
            Self::InputLength => {
                f.write_str("attention input lengths must match the declared shapes")
            }
            Self::InputValue => f.write_str("attention inputs must be finite and in [-32, 32]"),
            Self::InvalidGraph(error) => write!(f, "invalid attention MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for CausalAttentionError {}

/// Check flat row-major arrays and encode the three native F32 payloads.
///
/// Shape, all lengths, and all values are validated before encoding any input.
pub fn encode_batched_causal_attention_inputs(
    shape: CausalAttentionShape,
    queries: &[f32],
    keys: &[f32],
    values: &[f32],
) -> Result<[Vec<u8>; 3], CausalAttentionError> {
    shape.validate()?;
    let rows = shape.batch * shape.tokens;
    let query_key_count = (rows * shape.query_key_width) as usize;
    let value_count = (rows * shape.value_width) as usize;
    if queries.len() != query_key_count
        || keys.len() != query_key_count
        || values.len() != value_count
    {
        return Err(CausalAttentionError::InputLength);
    }
    let inputs = [queries, keys, values];
    if inputs
        .into_iter()
        .flatten()
        .any(|value| !(-MAX_INPUT..=MAX_INPUT).contains(value))
    {
        return Err(CausalAttentionError::InputValue);
    }
    Ok(inputs.map(f32_bytes))
}

/// Lower scaled dot-product causal attention for the given batch.
///
/// Each valid length applies to one batch member. Padded queries return
/// all positive zeros. Supply finite row-major inputs with features in
/// [−32, 32], and select an executor at the call site.
///
/// ```
/// use neural_graph_vm::causal_attention::{
///     build_batched_causal_attention, encode_batched_causal_attention_inputs, CausalAttentionShape,
/// };
/// let shape = CausalAttentionShape { batch: 2, tokens: 3, query_key_width: 2, value_width: 1 };
/// let lowered = build_batched_causal_attention(shape, &[3, 0]).unwrap();
/// let bytes = encode_batched_causal_attention_inputs(shape, &[0.0; 12], &[0.0; 12], &[0.0; 6]).unwrap();
/// assert_eq!(bytes[2].len(), 24);
/// assert_eq!(lowered.graph.outputs, [lowered.contexts]);
/// ```
pub fn build_batched_causal_attention(
    shape: CausalAttentionShape,
    valid_lengths: &[u32],
) -> Result<BatchedCausalAttentionGraph, CausalAttentionError> {
    lower_batched_causal_attention(shape, valid_lengths, false).map(|(forward, _)| forward)
}

/// Lower causal attention with context and probability readback, in that order.
///
/// The probability binding aliases the existing normalized weights. Masked keys
/// and padded queries have bitwise positive-zero probabilities. Input shapes,
/// numeric admission, and the context calculation match
/// [`build_batched_causal_attention`].
///
/// ```
/// use neural_graph_vm::causal_attention::{
///     build_batched_causal_attention_with_probabilities, CausalAttentionShape,
/// };
/// let shape = CausalAttentionShape { batch: 1, tokens: 2, query_key_width: 1, value_width: 1 };
/// let result = build_batched_causal_attention_with_probabilities(shape, &[2]).unwrap();
/// assert_eq!(result.forward.graph.outputs, [result.forward.contexts, result.probabilities]);
/// ```
pub fn build_batched_causal_attention_with_probabilities(
    shape: CausalAttentionShape,
    valid_lengths: &[u32],
) -> Result<BatchedCausalAttentionWithProbabilitiesGraph, CausalAttentionError> {
    lower_batched_causal_attention(shape, valid_lengths, true).map(|(forward, probabilities)| {
        BatchedCausalAttentionWithProbabilitiesGraph {
            forward,
            probabilities,
        }
    })
}

fn lower_batched_causal_attention(
    shape: CausalAttentionShape,
    valid_lengths: &[u32],
    output_probabilities: bool,
) -> Result<(BatchedCausalAttentionGraph, TensorId), CausalAttentionError> {
    shape.validate()?;
    let CausalAttentionShape {
        batch,
        tokens,
        query_key_width,
        value_width,
    } = shape;
    if valid_lengths.len() != batch as usize || valid_lengths.iter().any(|&length| length > tokens)
    {
        return Err(CausalAttentionError::InvalidValidLengths);
    }

    let mut builder = GraphBuilder::new();
    let query_key_shape = Shape::from(&[batch, tokens, query_key_width]);
    let queries = builder.input(DType::F32, query_key_shape.clone());
    let keys = builder.input(DType::F32, query_key_shape);
    let values = builder.input(DType::F32, Shape::from(&[batch, tokens, value_width]));
    let scores = scaled_scores(&mut builder, &queries, &keys, shape);

    let mut eligible = Vec::with_capacity((batch * tokens * tokens) as usize);
    for &length in valid_lengths {
        for query in 0..tokens {
            for key in 0..tokens {
                eligible.push(if query < length && key <= query {
                    1.0
                } else {
                    0.0
                });
            }
        }
    }
    let padding: Vec<_> = eligible
        .iter()
        .map(|&mask| if mask == 0.0 { EXCLUDED_SCORE } else { 0.0 })
        .collect();
    let mask = constant(&mut builder, &scores.shape.dims, &eligible);
    let weights = causal_weights(&mut builder, &scores, &mask, &padding);
    let contexts = weighted_context(&mut builder, &values, &weights, &mask, &eligible, shape);

    builder.output(&contexts);
    if output_probabilities {
        builder.output(&weights);
    }
    Ok((
        BatchedCausalAttentionGraph {
            graph: builder
                .build()
                .map_err(CausalAttentionError::InvalidGraph)?,
            queries: queries.id,
            keys: keys.id,
            values: values.id,
            contexts: contexts.id,
        },
        weights.id,
    ))
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn constant(builder: &mut GraphBuilder, shape: &[u32], values: &[f32]) -> Tensor {
    builder.constant(DType::F32, Shape::from(shape), f32_bytes(values))
}

fn scalar(builder: &mut GraphBuilder, number: f32, target: &Shape) -> Tensor {
    let literal = constant(builder, &[1, 1, 1], &[number]);
    builder.broadcast(&literal, target.clone())
}

fn scaled_scores(
    builder: &mut GraphBuilder,
    queries: &Tensor,
    keys: &Tensor,
    shape: CausalAttentionShape,
) -> Tensor {
    let CausalAttentionShape {
        batch,
        tokens,
        query_key_width: width,
        ..
    } = shape;
    let pairs = Shape::from(&[batch, tokens, tokens, width]);
    // Retain the same leading batch coordinate in both operands; introduce
    // distinct query and key axes before summing the product's feature axis.
    let queries = builder.reshape(queries, Shape::from(&[batch, tokens, 1, width]));
    let queries = builder.broadcast(&queries, pairs.clone());
    let keys = builder.reshape(keys, Shape::from(&[batch, 1, tokens, width]));
    let keys = builder.broadcast(&keys, pairs);
    let products = builder.mul(&queries, &keys);
    let dots = builder.reduce_sum(&products, vec![3], false);
    let scale = scalar(builder, (width as f32).sqrt(), &dots.shape);
    builder.div(&dots, &scale)
}

fn causal_weights(
    builder: &mut GraphBuilder,
    scores: &Tensor,
    mask: &Tensor,
    padding: &[f32],
) -> Tensor {
    let padding = constant(builder, &scores.shape.dims, padding);
    // |unscaled score| <= 32 * 32 * 16, so excluded positions cannot
    // win an active query's maximum. Both signs of zero add to the same
    // excluded score, independently of the original product.
    let truncated = builder.mul(scores, mask);
    let truncated = builder.add(&truncated, &padding);
    let max_row = builder.reduce_max(&truncated, vec![2], true);
    let max_row = builder.broadcast(&max_row, scores.shape.clone());
    let shift = builder.sub(&truncated, &max_row);
    let exponentials = builder.exp(&shift);
    let terms = builder.mul(&exponentials, mask);
    let denominator = builder.reduce_sum(&terms, vec![2], true);
    // A valid row contains a maximum contributing exactly one. An all-pad
    // row contributes zero; use one there so zero divided by zero never runs.
    let one = scalar(builder, 1.0, &denominator.shape);
    let denominator = builder.max(&denominator, &one);
    let denominator = builder.broadcast(&denominator, scores.shape.clone());
    builder.div(&terms, &denominator)
}

fn weighted_context(
    builder: &mut GraphBuilder,
    values: &Tensor,
    weights: &Tensor,
    mask: &Tensor,
    eligible: &[f32],
    shape: CausalAttentionShape,
) -> Tensor {
    let CausalAttentionShape {
        batch,
        tokens,
        value_width: width,
        ..
    } = shape;
    let pair_shape = Shape::from(&[batch, tokens, tokens, width]);
    let column_shape = Shape::from(&[batch, tokens, tokens, 1]);
    let values = builder.reshape(values, Shape::from(&[batch, 1, tokens, width]));
    let values = builder.broadcast(&values, pair_shape.clone());
    let mask = builder.reshape(mask, column_shape.clone());
    let mask = builder.broadcast(&mask, pair_shape.clone());

    let defaults: Vec<_> = eligible.iter().map(|&mask| 1.0 - mask).collect();
    let defaults = constant(builder, &[batch, tokens, tokens], &defaults);
    let defaults = builder.reshape(&defaults, column_shape.clone());
    let defaults = builder.broadcast(&defaults, pair_shape.clone());
    // Canonical +1 at every excluded key makes its zero-weight product
    // exactly +0 regardless of the original value sign.
    let values = builder.mul(&values, &mask);
    let values = builder.add(&values, &defaults);
    let weights = builder.reshape(weights, column_shape);
    let weights = builder.broadcast(&weights, pair_shape);
    let contributions = builder.mul(&weights, &values);
    builder.reduce_sum(&contributions, vec![2], false)
}
