//! Native F32 readback for one fixed tiny causal decoder block.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

mod batch;

pub use batch::{
    build_tiny_decoder_batch_graph, encode_tiny_decoder_batch_input, TinyDecoderBatchInputError,
    TinyDecoderBatchSize,
};

const STEPS: u32 = 3;
const WIDTH: u32 = 4;
const ATTENTION_WIDTH: u32 = 2;
const FFN_WIDTH: u32 = 6;
const LOGIT_WIDTH: u32 = 3;
const MAX_PARAMETER: f32 = 4.0;
const MAX_FEATURE: f32 = 2.0;
const EPSILON: f32 = 0.125;
const EXCLUDED_SCORE: f32 = -4096.0;

/// Fixed coefficient layout for the frozen decoder. Matrices are row major.
#[derive(Clone, Debug, PartialEq)]
pub struct TinyDecoderParameters {
    /// Query projection, 4 × 2.
    pub query_weights: [f32; 8],
    /// Key projection, 4 × 2.
    pub key_weights: [f32; 8],
    /// Value projection, 4 × 4.
    pub value_weights: [f32; 16],
    /// First layer normalization scale, indexed by feature.
    pub attention_scale: [f32; 4],
    /// First layer normalization offset, indexed by feature.
    pub attention_offset: [f32; 4],
    /// Feed-forward input projection, 4 × 6.
    pub feed_forward_input_weights: [f32; 24],
    /// Bias of the feed-forward input projection.
    pub feed_forward_input_bias: [f32; 6],
    /// Feed-forward output projection, 6 × 4.
    pub feed_forward_output_weights: [f32; 24],
    /// Bias of the feed-forward output projection.
    pub feed_forward_output_bias: [f32; 4],
    /// Second layer normalization scale, indexed by feature.
    pub feed_forward_scale: [f32; 4],
    /// Second layer normalization offset, indexed by feature.
    pub feed_forward_offset: [f32; 4],
    /// Logit projection, 4 × 3.
    pub readout_weights: [f32; 12],
    /// Logit projection bias.
    pub readout_bias: [f32; 3],
}

impl TinyDecoderParameters {
    /// Parse the fixed witness layout into its named, statically sized fields.
    ///
    /// Coefficient validation occurs when building the graph.
    pub fn from_flat(coefficients: [f32; 121]) -> Self {
        fn block<const N: usize>(source: &[f32; 121], base: usize) -> [f32; N] {
            std::array::from_fn(|index| source[base + index])
        }
        Self {
            query_weights: block(&coefficients, 0),
            key_weights: block(&coefficients, 8),
            value_weights: block(&coefficients, 16),
            attention_scale: block(&coefficients, 32),
            attention_offset: block(&coefficients, 36),
            feed_forward_input_weights: block(&coefficients, 40),
            feed_forward_input_bias: block(&coefficients, 64),
            feed_forward_output_weights: block(&coefficients, 70),
            feed_forward_output_bias: block(&coefficients, 94),
            feed_forward_scale: block(&coefficients, 98),
            feed_forward_offset: block(&coefficients, 102),
            readout_weights: block(&coefficients, 106),
            readout_bias: block(&coefficients, 118),
        }
    }

    fn within_bounds(&self) -> bool {
        let coefficients: [&[f32]; 13] = [
            &self.query_weights,
            &self.key_weights,
            &self.value_weights,
            &self.attention_scale,
            &self.attention_offset,
            &self.feed_forward_input_weights,
            &self.feed_forward_input_bias,
            &self.feed_forward_output_weights,
            &self.feed_forward_output_bias,
            &self.feed_forward_scale,
            &self.feed_forward_offset,
            &self.readout_weights,
            &self.readout_bias,
        ];
        coefficients
            .into_iter()
            .flatten()
            .all(|value| value.abs() <= MAX_PARAMETER)
    }
}

/// Validated graph and its public tensor bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TinyDecoderGraph {
    /// MatrixIR graph with owned F32 coefficients.
    pub graph: Graph,
    /// Chronological features. Batched graphs add a leading example axis to `[3, 4]`.
    pub input: TensorId,
    /// Corresponding logits, with `[3, 3]` per example.
    pub logits: TensorId,
}

/// A violated decoder input contract or a rejected MatrixIR graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TinyDecoderError {
    /// Each parameter must be finite and in [−4, 4].
    ParameterOutOfRange,
    /// Each input feature must be finite and in [−2, 2].
    InputOutOfRange,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for TinyDecoderError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ParameterOutOfRange => {
                output.write_str("decoder parameters must be finite and in [-4, 4]")
            }
            Self::InputOutOfRange => {
                output.write_str("decoder input features must be finite and in [-2, 2]")
            }
            Self::InvalidGraph(error) => {
                write!(output, "invalid decoder MatrixIR graph: {error:?}")
            }
        }
    }
}

impl std::error::Error for TinyDecoderError {}

/// Check and encode token features as little-endian F32 `[3, 4]` bytes.
///
/// Callers that bypass this encoder must enforce the same bounds.
pub fn encode_tiny_decoder_input(features: &[f32; 12]) -> Result<[u8; 48], TinyDecoderError> {
    let mut encoded = [0; 48];
    for (value, bytes) in features.iter().zip(encoded.as_chunks_mut::<4>().0) {
        if !(-MAX_FEATURE..=MAX_FEATURE).contains(value) {
            return Err(TinyDecoderError::InputOutOfRange);
        }
        *bytes = value.to_le_bytes();
    }
    Ok(encoded)
}

/// Lower one causal attention block, two post-normalizers, and a logit readout.
///
/// The graph expects checked, row-major features. Choose and drive an executor
/// at the call site. Arithmetic uses the selected backend's F32 behavior.
///
/// ```
/// use neural_graph_vm::tiny_decoder::{
///     build_tiny_decoder_graph, encode_tiny_decoder_input, TinyDecoderParameters,
/// };
///
/// let parameters = TinyDecoderParameters::from_flat([0.0; 121]);
/// let lowered = build_tiny_decoder_graph(&parameters).unwrap();
/// assert_eq!(lowered.graph.outputs, [lowered.logits]);
/// assert_eq!(encode_tiny_decoder_input(&[0.0; 12]).unwrap().len(), 48);
/// ```
pub fn build_tiny_decoder_graph(
    parameters: &TinyDecoderParameters,
) -> Result<TinyDecoderGraph, TinyDecoderError> {
    if !parameters.within_bounds() {
        return Err(TinyDecoderError::ParameterOutOfRange);
    }

    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&[STEPS, WIDTH]));
    let context = causal_attention(&mut builder, &input, parameters);
    let logits = decoder_logits(&mut builder, &input, &context, parameters);
    builder.output(&logits);
    Ok(TinyDecoderGraph {
        graph: builder.build().map_err(TinyDecoderError::InvalidGraph)?,
        input: input.id,
        logits: logits.id,
    })
}

fn decoder_logits(
    builder: &mut GraphBuilder,
    input: &Tensor,
    context: &Tensor,
    parameters: &TinyDecoderParameters,
) -> Tensor {
    let first = postnorm(
        builder,
        input,
        context,
        &parameters.attention_scale,
        &parameters.attention_offset,
    );
    let hidden = affine(
        builder,
        &first,
        &parameters.feed_forward_input_weights,
        FFN_WIDTH,
        Some(&parameters.feed_forward_input_bias),
    );
    let zero = scalar(builder, 0.0, &hidden.shape);
    let activated = builder.max(&hidden, &zero);
    let projected = affine(
        builder,
        &activated,
        &parameters.feed_forward_output_weights,
        WIDTH,
        Some(&parameters.feed_forward_output_bias),
    );
    let second = postnorm(
        builder,
        &first,
        &projected,
        &parameters.feed_forward_scale,
        &parameters.feed_forward_offset,
    );
    affine(
        builder,
        &second,
        &parameters.readout_weights,
        LOGIT_WIDTH,
        Some(&parameters.readout_bias),
    )
}

fn constant(builder: &mut GraphBuilder, shape: &[u32], values: &[f32]) -> Tensor {
    builder.constant(
        DType::F32,
        Shape::from(shape),
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
    )
}

fn scalar(builder: &mut GraphBuilder, value: f32, shape: &Shape) -> Tensor {
    let literal = constant(builder, &vec![1; shape.rank()], &[value]);
    builder.broadcast(&literal, shape.clone())
}

fn affine(
    builder: &mut GraphBuilder,
    input: &Tensor,
    weights: &[f32],
    features: u32,
    bias: Option<&[f32]>,
) -> Tensor {
    let weights = constant(builder, &[input.shape.dims[1], features], weights);
    let result = builder.matmul(input, &weights);
    if let Some(bias) = bias {
        let bias = constant(builder, &[1, features], bias);
        let bias = builder.broadcast(&bias, result.shape.clone());
        builder.add(&result, &bias)
    } else {
        result
    }
}

fn postnorm(
    builder: &mut GraphBuilder,
    residual: &Tensor,
    branch: &Tensor,
    scale: &[f32; 4],
    offset: &[f32; 4],
) -> Tensor {
    // Compute moments independently for each token row. Epsilon stays
    // strictly positive even when the feature vector is constant.
    let shape = residual.shape.clone();
    let joined = builder.add(residual, branch);
    let mean = builder.reduce_mean(&joined, vec![1], true);
    let mean = builder.broadcast(&mean, shape.clone());
    let centered = builder.sub(&joined, &mean);
    let squares = builder.mul(&centered, &centered);
    let variance = builder.reduce_mean(&squares, vec![1], true);
    let epsilon = scalar(builder, EPSILON, &variance.shape);
    let denominator = builder.add(&variance, &epsilon);
    let denominator = builder.sqrt(&denominator);
    let denominator = builder.broadcast(&denominator, shape.clone());
    let normalized = builder.div(&centered, &denominator);
    let scale = constant(builder, &[1, WIDTH], scale);
    let scale = builder.broadcast(&scale, shape.clone());
    let offset = constant(builder, &[1, WIDTH], offset);
    let offset = builder.broadcast(&offset, shape);
    let scaled = builder.mul(&normalized, &scale);
    builder.add(&scaled, &offset)
}

fn causal_mask() -> [f32; 9] {
    std::array::from_fn(|cell| {
        let query_index = cell / STEPS as usize;
        let key_index = cell % STEPS as usize;
        if key_index <= query_index {
            1.0
        } else {
            0.0
        }
    })
}

fn causal_attention(
    builder: &mut GraphBuilder,
    input: &Tensor,
    parameters: &TinyDecoderParameters,
) -> Tensor {
    let query = affine(
        builder,
        input,
        &parameters.query_weights,
        ATTENTION_WIDTH,
        None,
    );
    let key = affine(
        builder,
        input,
        &parameters.key_weights,
        ATTENTION_WIDTH,
        None,
    );
    let value = affine(builder, input, &parameters.value_weights, WIDTH, None);
    let key = builder.transpose(&key, vec![1, 0]);
    let raw = builder.matmul(&query, &key);
    let scale = scalar(builder, (ATTENTION_WIDTH as f32).sqrt(), &raw.shape);
    let scores = builder.div(&raw, &scale);

    let eligible = causal_mask();
    let weights = causal_weights(builder, &scores, &eligible, 1);

    isolate_and_mix(builder, &weights, &value, eligible)
}

fn causal_weights(
    builder: &mut GraphBuilder,
    scores: &Tensor,
    eligible: &[f32],
    key_axis: u32,
) -> Tensor {
    let padding: Vec<_> = eligible
        .iter()
        .map(|&mask| (1.0 - mask) * EXCLUDED_SCORE)
        .collect();
    let mask = constant(builder, &scores.shape.dims, eligible);
    let padding = constant(builder, &scores.shape.dims, &padding);
    // |score| <= 2048. Adding -4096 after multiplying an excluded score
    // by zero makes the maximum independent of that score and its sign.
    let truncated = builder.mul(scores, &mask);
    let truncated = builder.add(&truncated, &padding);
    let maximum = builder.reduce_max(&truncated, vec![key_axis], true);
    let maximum = builder.broadcast(&maximum, scores.shape.clone());
    let shifted = builder.sub(&truncated, &maximum);
    let exponentials = builder.exp(&shifted);
    // Explicit zeroes enforce eligibility even without exponent underflow.
    let terms = builder.mul(&exponentials, &mask);
    let sum = builder.reduce_sum(&terms, vec![key_axis], true);
    let one = scalar(builder, 1.0, &sum.shape);
    let denominator = builder.max(&sum, &one);
    let denominator = builder.broadcast(&denominator, scores.shape.clone());
    builder.div(&terms, &denominator)
}

fn isolate_and_mix(
    builder: &mut GraphBuilder,
    weights: &Tensor,
    values: &Tensor,
    eligible: [f32; 9],
) -> Tensor {
    let dimensions = [STEPS, STEPS, WIDTH];
    let shape = Shape::from(&dimensions);
    let values = builder.reshape(values, Shape::from(&[1, STEPS, WIDTH]));
    let values = builder.broadcast(&values, shape.clone());
    let eligible: [f32; 36] = std::array::from_fn(|cell| eligible[cell / WIDTH as usize]);
    let defaults = eligible.map(|mask| 1.0 - mask);
    let mask = constant(builder, &dimensions, &eligible);
    let defaults = constant(builder, &dimensions, &defaults);
    // Give excluded values a canonical +1, so multiplying by a zero
    // weight yields +0 independently of the future value's sign.
    let values = builder.mul(&values, &mask);
    let values = builder.add(&values, &defaults);
    let weights = builder.reshape(weights, Shape::from(&[STEPS, STEPS, 1]));
    let weights = builder.broadcast(&weights, shape);
    let contributions = builder.mul(&weights, &values);
    builder.reduce_sum(&contributions, vec![1], false)
}
