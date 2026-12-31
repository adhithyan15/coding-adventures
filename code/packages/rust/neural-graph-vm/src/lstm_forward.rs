//! Fixed-step native F32 LSTM with separate persistent cell and hidden readback.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 256;
const MAX_STEPS: u32 = 16;
const MAX_WIDTH: usize = 8;
const MAX_MAGNITUDE: f32 = 2.0;
const TANH_SATURATION: f32 = 10.0;

/// Maximum initial raw cell magnitude for a continuation.
///
/// At this binary32 endpoint the next outward word is two units away.
/// The largest possible write has magnitude one. Adding it to a retained
/// endpoint rounds back to the endpoint with round-to-nearest, ties-to-even.
pub const MAX_LSTM_CELL_MAGNITUDE: f32 = 16_777_216.0;

/// Borrowed coefficients for one affine projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LstmGateParameters<'a> {
    /// One scalar feature weight per destination.
    pub input_weights: &'a [f32],
    /// Source-major recurrent matrix from the previous hidden state.
    pub recurrent_weights: &'a [f32],
    /// One offset per destination.
    pub biases: &'a [f32],
}

/// Frozen coefficients shared across all timesteps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LstmForwardParameters<'a> {
    /// Sigmoid gate controlling the candidate write to the cell.
    pub input: LstmGateParameters<'a>,
    /// Sigmoid gate controlling retention of the previous cell.
    pub forget: LstmGateParameters<'a>,
    /// Tanh candidate to write to the cell.
    pub candidate: LstmGateParameters<'a>,
    /// Sigmoid gate controlling the squashed cell's hidden readout.
    pub read: LstmGateParameters<'a>,
}

/// Validated graph and chronological tensor bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LstmForwardGraph {
    /// F32 graph with interleaved cell and hidden outputs per timestep.
    pub graph: Graph,
    /// One `[batch, 1]` sample column per timestep.
    pub samples: Vec<TensorId>,
    /// Unsquashed `[batch, width]` cells after each timestep.
    pub cells: Vec<TensorId>,
    /// Exposed `[batch, width]` hidden states after each timestep.
    pub hidden: Vec<TensorId>,
}

/// A bounded LSTM graph with caller-owned initial and final state bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LstmContinuationGraph {
    /// The sample inputs and chronological state outputs.
    pub forward: LstmForwardGraph,
    /// First graph input, a row-major F32 `[batch, width]` raw cell.
    pub initial_cell: TensorId,
    /// Second graph input, a row-major F32 `[batch, width]` exposed hidden state.
    pub initial_hidden: TensorId,
    /// Final existing raw cell output, for the next chunk's initial cell.
    pub next_cell: TensorId,
    /// Final existing exposed hidden output, for the next chunk's initial hidden state.
    pub next_hidden: TensorId,
    state_words: usize,
}

impl LstmContinuationGraph {
    /// Validate and encode initial state in graph input order, cell then hidden.
    ///
    /// Each slice has `batch * width` finite row-major F32 words. Cell
    /// magnitude is at most [`MAX_LSTM_CELL_MAGNITUDE`]; hidden magnitude
    /// is at most one. The encoding preserves each word's bits.
    pub fn encode_initial_state(
        &self,
        cell: &[f32],
        hidden: &[f32],
    ) -> Result<[Vec<u8>; 2], LstmInitialStateError> {
        if cell.len() != self.state_words || hidden.len() != self.state_words {
            return Err(LstmInitialStateError::Length);
        }
        if !cell
            .iter()
            .all(|value| (-MAX_LSTM_CELL_MAGNITUDE..=MAX_LSTM_CELL_MAGNITUDE).contains(value))
        {
            return Err(LstmInitialStateError::CellValue);
        }
        if !hidden.iter().all(|value| (-1.0..=1.0).contains(value)) {
            return Err(LstmInitialStateError::HiddenValue);
        }
        Ok([f32_bytes(cell), f32_bytes(hidden)])
    }
}

/// Rejected caller-provided initial state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LstmInitialStateError {
    /// A slice does not have batch times width words.
    Length,
    /// A raw cell word is nonfinite or outside the cell domain.
    CellValue,
    /// A hidden word is nonfinite or outside [−1, 1].
    HiddenValue,
}

impl fmt::Display for LstmInitialStateError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length => output.write_str("LSTM state lengths must equal batch times width"),
            Self::CellValue => {
                output.write_str("LSTM cell must be finite and in [-16777216, 16777216]")
            }
            Self::HiddenValue => {
                output.write_str("LSTM hidden state must be finite and in [-1, 1]")
            }
        }
    }
}

impl std::error::Error for LstmInitialStateError {}

/// Rejected dimensions, coefficients, samples, or MatrixIR graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LstmForwardError {
    /// Batch, time or width is outside its bounded positive range.
    InvalidShape,
    /// A gate has the wrong number of weights or biases.
    ParameterLength,
    /// A parameter is nonfinite or outside [−2, 2].
    ParameterValue,
    /// The sample count differs from batch times steps.
    InputLength,
    /// A sample is nonfinite or outside [−2, 2].
    InputValue,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for LstmForwardError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => {
                output.write_str("LSTM requires 1–256 rows, 1–16 steps, and state width 1–8")
            }
            Self::ParameterLength => {
                output.write_str("LSTM parameter lengths must match the state width")
            }
            Self::ParameterValue => {
                output.write_str("LSTM parameters must be finite and in [-2, 2]")
            }
            Self::InputLength => output.write_str("LSTM sample count must equal batch times steps"),
            Self::InputValue => output.write_str("LSTM samples must be finite and in [-2, 2]"),
            Self::InvalidGraph(error) => write!(output, "invalid LSTM MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for LstmForwardError {}

/// Validate and encode time-major samples into chronological little-endian columns.
pub fn encode_lstm_input_columns(
    batch: u32,
    steps: u32,
    samples: &[f32],
) -> Result<Vec<Vec<u8>>, LstmForwardError> {
    validate_counts(batch, steps)?;
    if samples.len() != (batch * steps) as usize {
        return Err(LstmForwardError::InputLength);
    }
    if !samples.iter().all(in_range) {
        return Err(LstmForwardError::InputValue);
    }
    Ok(samples
        .chunks_exact(batch as usize)
        .map(f32_bytes)
        .collect())
}

/// Lower a frozen NN11 LSTM with zero initial cell and hidden state.
///
/// Supply finite samples in [−2, 2]. The input gate controls the candidate
/// write and the forget gate retains the raw cell. The read gate applies
/// only to the hidden output. The caller chooses the executor.
///
/// ```
/// use neural_graph_vm::lstm_forward::{
///     build_lstm_forward_graph, encode_lstm_input_columns, LstmForwardParameters, LstmGateParameters,
/// };
/// let half = LstmGateParameters { input_weights: &[0.0], recurrent_weights: &[0.0], biases: &[0.0] };
/// let candidate = LstmGateParameters { input_weights: &[1.0], ..half };
/// let parameters = LstmForwardParameters { input: half, forget: half, candidate, read: half };
/// let lowered = build_lstm_forward_graph(1, 2, &parameters).unwrap();
/// let samples = encode_lstm_input_columns(1, 2, &[0.5, 0.0]).unwrap();
/// assert_eq!(samples.len(), lowered.samples.len());
/// assert_eq!(&lowered.graph.outputs[..2], &[lowered.cells[0], lowered.hidden[0]]);
/// ```
pub fn build_lstm_forward_graph(
    batch: u32,
    steps: u32,
    parameters: &LstmForwardParameters<'_>,
) -> Result<LstmForwardGraph, LstmForwardError> {
    build_lstm_graph(batch, steps, parameters, false).map(|(forward, _)| forward)
}

/// Lower a frozen LSTM chunk whose initial state is supplied by the caller.
///
/// The first two graph inputs are cell and hidden, followed by chronological
/// sample columns from [`encode_lstm_input_columns`]. Use
/// [`LstmContinuationGraph::encode_initial_state`] for admitted initial
/// tensors. The final bindings can be used as the next chunk's state after
/// successful execution and readback. Dimension and coefficient limits
/// match [`build_lstm_forward_graph`].
pub fn build_lstm_continuation_graph(
    batch: u32,
    steps: u32,
    parameters: &LstmForwardParameters<'_>,
) -> Result<LstmContinuationGraph, LstmForwardError> {
    let (forward, initial) = build_lstm_graph(batch, steps, parameters, true)?;
    let [initial_cell, initial_hidden] = initial.expect("explicit initial state inputs");
    let last = steps as usize - 1;
    Ok(LstmContinuationGraph {
        initial_cell,
        initial_hidden,
        next_cell: forward.cells[last],
        next_hidden: forward.hidden[last],
        state_words: batch as usize * parameters.input.input_weights.len(),
        forward,
    })
}

fn build_lstm_graph(
    batch: u32,
    steps: u32,
    parameters: &LstmForwardParameters<'_>,
    explicit_state: bool,
) -> Result<(LstmForwardGraph, Option<[TensorId; 2]>), LstmForwardError> {
    validate_counts(batch, steps)?;
    let width = parameters.input.input_weights.len();
    if !(1..=MAX_WIDTH).contains(&width) {
        return Err(LstmForwardError::InvalidShape);
    }
    let gates = [
        parameters.input,
        parameters.forget,
        parameters.candidate,
        parameters.read,
    ];
    if gates.iter().any(|g| {
        g.input_weights.len() != width
            || g.recurrent_weights.len() != width * width
            || g.biases.len() != width
    }) {
        return Err(LstmForwardError::ParameterLength);
    }
    if !gates.iter().all(|g| {
        g.input_weights
            .iter()
            .chain(g.recurrent_weights)
            .chain(g.biases)
            .all(in_range)
    }) {
        return Err(LstmForwardError::ParameterValue);
    }

    let mut builder = GraphBuilder::new();
    let width = width as u32;
    let state_shape = Shape::from(&[batch, width]);
    let initial: Option<[Tensor; 2]> = explicit_state
        .then(|| std::array::from_fn(|_| builder.input(DType::F32, state_shape.clone())));
    let initial_bindings = initial.as_ref().map(|[cell, hidden]| [cell.id, hidden.id]);
    let sample_shape = Shape::from(&[batch, 1]);
    let samples: Vec<_> = (0..steps)
        .map(|_| builder.input(DType::F32, sample_shape.clone()))
        .collect();
    let [input, forget, candidate, read] =
        gates.map(|gate| AffineGate::pack(&mut builder, width, &state_shape, gate));
    let zero = scalar(&mut builder, 0.0, &state_shape);
    let one = scalar(&mut builder, 1.0, &state_shape);
    let continuation_limits = explicit_state.then(|| {
        [
            scalar(&mut builder, -TANH_SATURATION, &state_shape),
            scalar(&mut builder, TANH_SATURATION, &state_shape),
            builder.neg(&one),
        ]
    });
    let [mut cell, mut hidden] = initial.unwrap_or_else(|| [zero.clone(), zero.clone()]);

    let mut cells = Vec::with_capacity(samples.len());
    let mut hiddens = Vec::with_capacity(samples.len());
    for sample in &samples {
        // Each gate observes the same previous hidden vector.
        let input_logit = input.project(&mut builder, sample, &hidden);
        let write = sigmoid(&mut builder, &input_logit, &zero, &one);
        let forget_logit = forget.project(&mut builder, sample, &hidden);
        let retain = sigmoid(&mut builder, &forget_logit, &zero, &one);
        let candidate_logit = candidate.project(&mut builder, sample, &hidden);
        let content = builder.tanh(&candidate_logit);
        let read_logit = read.project(&mut builder, sample, &hidden);
        let expose = sigmoid(&mut builder, &read_logit, &zero, &one);

        // The sigmoid is nonnegative. Its upper bound and the candidate's
        // unit interval keep the two raw cell terms in their F32 envelopes.
        let (write, retain, content) = if let Some([_, _, negative_one]) = &continuation_limits {
            (
                builder.min(&write, &one),
                builder.min(&retain, &one),
                clamp(&mut builder, &content, negative_one, &one),
            )
        } else {
            (write, retain, content)
        };
        let retained = builder.mul(&retain, &cell);
        let written = builder.mul(&write, &content);
        cell = builder.add(&retained, &written);
        // At ±10, tanh already rounds to ±1 in F32. Bound the readout
        // argument for backends whose tanh can overflow internally at large
        // arguments, and preserve the separate unsquashed recurrence.
        let readout = match &continuation_limits {
            Some([lower, upper, _]) => clamp(&mut builder, &cell, lower, upper),
            None => cell.clone(),
        };
        let squashed = builder.tanh(&readout);
        let exposed = builder.mul(&expose, &squashed);
        // A native tanh approximation can overshoot unity by one ULP.
        // Keep the carried hidden words admissible at the next boundary.
        hidden = match &continuation_limits {
            Some([_, _, negative_one]) => clamp(&mut builder, &exposed, negative_one, &one),
            None => exposed,
        };

        // Save the real memory before the readout squashing.
        builder.output(&cell);
        builder.output(&hidden);
        cells.push(cell.id);
        hiddens.push(hidden.id);
    }
    Ok((
        LstmForwardGraph {
            graph: builder.build().map_err(LstmForwardError::InvalidGraph)?,
            samples: samples.into_iter().map(|sample| sample.id).collect(),
            cells,
            hidden: hiddens,
        },
        initial_bindings,
    ))
}

fn validate_counts(batch: u32, steps: u32) -> Result<(), LstmForwardError> {
    if (1..=MAX_BATCH).contains(&batch) && (1..=MAX_STEPS).contains(&steps) {
        Ok(())
    } else {
        Err(LstmForwardError::InvalidShape)
    }
}

fn in_range(value: &f32) -> bool {
    (-MAX_MAGNITUDE..=MAX_MAGNITUDE).contains(value)
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn constant(builder: &mut GraphBuilder, dimensions: &[u32], values: &[f32]) -> Tensor {
    builder.constant(DType::F32, Shape::from(dimensions), f32_bytes(values))
}

fn scalar(builder: &mut GraphBuilder, value: f32, target: &Shape) -> Tensor {
    let literal = constant(builder, &[1, 1], &[value]);
    builder.broadcast(&literal, target.clone())
}

struct AffineGate {
    input: Tensor,
    recurrent: Tensor,
    bias: Tensor,
}

impl AffineGate {
    fn pack(
        builder: &mut GraphBuilder,
        width: u32,
        shape: &Shape,
        gate: LstmGateParameters<'_>,
    ) -> Self {
        let input = constant(builder, &[1, width], gate.input_weights);
        let recurrent = constant(builder, &[width, width], gate.recurrent_weights);
        let bias = constant(builder, &[1, width], gate.biases);
        let bias = builder.broadcast(&bias, shape.clone());
        Self {
            input,
            recurrent,
            bias,
        }
    }

    fn project(&self, builder: &mut GraphBuilder, x: &Tensor, hidden: &Tensor) -> Tensor {
        let feature = builder.matmul(x, &self.input);
        let memory = builder.matmul(hidden, &self.recurrent);
        let sum = builder.add(&feature, &memory);
        builder.add(&sum, &self.bias)
    }
}

fn sigmoid(builder: &mut GraphBuilder, logit: &Tensor, zero: &Tensor, one: &Tensor) -> Tensor {
    // Both exponentials receive nonpositive arguments, and the divisor
    // stays at least one even when its exponential underflows to zero.
    let nonpositive = builder.min(logit, zero);
    let numerator = builder.exp(&nonpositive);
    let magnitude = builder.abs(logit);
    let negative_magnitude = builder.neg(&magnitude);
    let exp = builder.exp(&negative_magnitude);
    let denominator = builder.add(one, &exp);
    builder.div(&numerator, &denominator)
}

fn clamp(builder: &mut GraphBuilder, value: &Tensor, lower: &Tensor, upper: &Tensor) -> Tensor {
    let floored = builder.max(value, lower);
    builder.min(&floored, upper)
}
