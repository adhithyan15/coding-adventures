//! Fixed-step native F32 GRU with reset-before and chronological state readback.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 256;
const MAX_STEPS: u32 = 16;
const MAX_WIDTH: usize = 8;
const MAX_MAGNITUDE: f32 = 2.0;

/// Borrowed coefficients for one gate or candidate projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GruGateParameters<'a> {
    /// One input multiplier per destination state channel.
    pub input_weights: &'a [f32],
    /// A square row-major matrix indexed by source state, then destination.
    pub recurrent_weights: &'a [f32],
    /// One offset per destination state channel.
    pub biases: &'a [f32],
}

/// Frozen coefficients shared at every time step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GruForwardParameters<'a> {
    /// The gate applied to source state channels before candidate recurrence.
    pub reset: GruGateParameters<'a>,
    /// The fraction of the candidate written, using the NN11 update convention.
    pub update: GruGateParameters<'a>,
    /// The tanh candidate's input, recurrent, and bias coefficients.
    pub candidate: GruGateParameters<'a>,
}

/// Validated graph with time-ordered input and state bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GruForwardGraph {
    /// Native F32 graph with owned parameter bytes and zero initial state.
    pub graph: Graph,
    /// `[batch, 1]` sample columns in chronological order.
    pub samples: Vec<TensorId>,
    /// `[batch, width]` post-step state outputs in chronological order.
    pub states: Vec<TensorId>,
}

/// An invalid shape, payload, or generated graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GruForwardError {
    /// Batch, time, or state width lies outside the positive bounded range.
    InvalidShape,
    /// A gate's parameter dimensions are inconsistent with the state width.
    ParameterLength,
    /// A parameter is nonfinite or lies outside [−2, 2].
    ParameterValue,
    /// Sample length does not equal batch times steps.
    InputLength,
    /// A sample is nonfinite or lies outside [−2, 2].
    InputValue,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for GruForwardError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => {
                output.write_str("GRU requires 1–256 rows, 1–16 steps, and state width 1–8")
            }
            Self::ParameterLength => {
                output.write_str("GRU parameter lengths must agree with the state width")
            }
            Self::ParameterValue => {
                output.write_str("GRU parameters must be finite and in [-2, 2]")
            }
            Self::InputLength => output.write_str("GRU sample length must equal batch times steps"),
            Self::InputValue => output.write_str("GRU samples must be finite and in [-2, 2]"),
            Self::InvalidGraph(error) => write!(output, "invalid GRU MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for GruForwardError {}

/// Check and encode time-major samples into chronological little-endian columns.
///
/// Sample `step * batch + row` is row `row` of the returned column for `step`.
pub fn encode_gru_input_columns(
    batch: u32,
    steps: u32,
    samples: &[f32],
) -> Result<Vec<Vec<u8>>, GruForwardError> {
    validate_counts(batch, steps)?;
    if samples.len() != (batch * steps) as usize {
        return Err(GruForwardError::InputLength);
    }
    if !samples.iter().all(in_range) {
        return Err(GruForwardError::InputValue);
    }
    Ok(samples
        .chunks_exact(batch as usize)
        .map(f32_bytes)
        .collect())
}

/// Lower a frozen zero-initial GRU cell with an explicit time horizon.
///
/// The reset gate multiplies the preceding state before candidate recurrence.
/// An update of one writes the candidate. Supply finite samples from
/// [−2, 2] and choose the executor at the call site.
///
/// ```
/// use neural_graph_vm::gru_forward::{
///     build_gru_forward_graph, encode_gru_input_columns, GruForwardParameters, GruGateParameters,
/// };
/// let half = GruGateParameters { input_weights: &[0.0], recurrent_weights: &[0.0], biases: &[0.0] };
/// let candidate = GruGateParameters { input_weights: &[1.0], ..half };
/// let parameters = GruForwardParameters { reset: half, update: half, candidate };
/// let lowered = build_gru_forward_graph(1, 2, &parameters).unwrap();
/// let encoded = encode_gru_input_columns(1, 2, &[0.5, 0.0]).unwrap();
/// assert_eq!(encoded.len(), lowered.samples.len());
/// assert_eq!(lowered.states, lowered.graph.outputs);
/// ```
pub fn build_gru_forward_graph(
    batch: u32,
    steps: u32,
    parameters: &GruForwardParameters<'_>,
) -> Result<GruForwardGraph, GruForwardError> {
    validate_counts(batch, steps)?;
    let width = parameters.reset.input_weights.len();
    if !(1..=MAX_WIDTH).contains(&width) {
        return Err(GruForwardError::InvalidShape);
    }
    let gates = [parameters.reset, parameters.update, parameters.candidate];
    if gates.iter().any(|gate| {
        gate.input_weights.len() != width
            || gate.recurrent_weights.len() != width * width
            || gate.biases.len() != width
    }) {
        return Err(GruForwardError::ParameterLength);
    }
    if !gates.iter().all(|gate| {
        gate.input_weights
            .iter()
            .chain(gate.recurrent_weights)
            .chain(gate.biases)
            .all(in_range)
    }) {
        return Err(GruForwardError::ParameterValue);
    }

    let mut builder = GraphBuilder::new();
    let sample_shape = Shape::from(&[batch, 1]);
    let samples: Vec<_> = (0..steps)
        .map(|_| builder.input(DType::F32, sample_shape.clone()))
        .collect();
    let width = width as u32;
    let state_shape = Shape::from(&[batch, width]);
    let [reset, update, candidate] =
        gates.map(|gate| GraphGate::pack(&mut builder, width, &state_shape, gate));
    let zero = scalar(&mut builder, 0.0, &state_shape);
    let one = scalar(&mut builder, 1.0, &state_shape);

    let mut previous = zero.clone();
    let mut states = Vec::with_capacity(samples.len());
    for sample in &samples {
        let reset_logits = reset.affine(&mut builder, sample, &previous);
        let reset_gate = sigmoid(&mut builder, &reset_logits, &zero, &one);
        let update_logits = update.affine(&mut builder, sample, &previous);
        let write_gate = sigmoid(&mut builder, &update_logits, &zero, &one);

        // Reset-before applies the reset in source space. With non-diagonal
        // weights it differs from resetting the projected destination rows.
        let reset_state = builder.mul(&reset_gate, &previous);
        let candidate_logits = candidate.affine(&mut builder, sample, &reset_state);
        let fresh = builder.tanh(&candidate_logits);
        let retain_gate = builder.sub(&one, &write_gate);
        let retained = builder.mul(&retain_gate, &previous);
        let written = builder.mul(&write_gate, &fresh);
        previous = builder.add(&retained, &written);
        builder.output(&previous);
        states.push(previous.id);
    }

    Ok(GruForwardGraph {
        graph: builder.build().map_err(GruForwardError::InvalidGraph)?,
        samples: samples.into_iter().map(|sample| sample.id).collect(),
        states,
    })
}

fn validate_counts(batch: u32, steps: u32) -> Result<(), GruForwardError> {
    if (1..=MAX_BATCH).contains(&batch) && (1..=MAX_STEPS).contains(&steps) {
        Ok(())
    } else {
        Err(GruForwardError::InvalidShape)
    }
}

fn in_range(value: &f32) -> bool {
    (-MAX_MAGNITUDE..=MAX_MAGNITUDE).contains(value)
}

pub(super) fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn constant(builder: &mut GraphBuilder, dimensions: &[u32], values: &[f32]) -> Tensor {
    builder.constant(DType::F32, Shape::from(dimensions), f32_bytes(values))
}

pub(super) fn scalar(builder: &mut GraphBuilder, value: f32, target: &Shape) -> Tensor {
    let literal = constant(builder, &[1, 1], &[value]);
    builder.broadcast(&literal, target.clone())
}

struct GraphGate {
    input_weights: Tensor,
    recurrent_weights: Tensor,
    bias: Tensor,
}

impl GraphGate {
    fn pack(
        builder: &mut GraphBuilder,
        width: u32,
        shape: &Shape,
        gate: GruGateParameters<'_>,
    ) -> Self {
        let input_weights = constant(builder, &[1, width], gate.input_weights);
        let recurrent_weights = constant(builder, &[width, width], gate.recurrent_weights);
        let biases = constant(builder, &[1, width], gate.biases);
        let bias = builder.broadcast(&biases, shape.clone());
        Self {
            input_weights,
            recurrent_weights,
            bias,
        }
    }

    fn affine(&self, builder: &mut GraphBuilder, sample: &Tensor, state: &Tensor) -> Tensor {
        let from_input = builder.matmul(sample, &self.input_weights);
        let from_state = builder.matmul(state, &self.recurrent_weights);
        let sum = builder.add(&from_input, &from_state);
        builder.add(&sum, &self.bias)
    }
}

pub(super) fn sigmoid(builder: &mut GraphBuilder, logits: &Tensor, zero: &Tensor, one: &Tensor) -> Tensor {
    // Both exponential arguments are nonpositive, and adding one ensures
    // a finite nonzero divisor for either sign of the preactivation.
    let nonpositive = builder.min(logits, zero);
    let numerator = builder.exp(&nonpositive);
    let magnitude = builder.abs(logits);
    let negative_magnitude = builder.neg(&magnitude);
    let exp = builder.exp(&negative_magnitude);
    let denominator = builder.add(one, &exp);
    builder.div(&numerator, &denominator)
}
