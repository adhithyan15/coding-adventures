//! Fixed-step vector-state tanh Elman lowering with chronological state readback.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 65_535;
const MAX_STEPS: u32 = 64;
const MAX_WIDTH: usize = 16;
const MAX_TENSOR_ELEMENTS: u64 = 16 * 1024 * 1024;
const MAX_MATMUL_TERMS: u64 = 32 * 1024 * 1024;

/// Shared, finite F32 weights for one scalar sample per time step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorElmanForwardParameters<'a> {
    /// One input multiplier per destination. The length is the state width.
    pub input_weights: &'a [f32],
    /// A square row-major matrix indexed by source state, then destination.
    pub recurrent_weights: &'a [f32],
    /// One offset per destination.
    pub biases: &'a [f32],
}

/// Validated lowering and the tensor IDs needed to supply inputs and read states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VectorElmanForwardGraph {
    /// MatrixIR graph with row-major F32 tensors and owned parameter bytes.
    pub graph: Graph,
    /// First input, shaped `[batch, width]`.
    pub initial_state: TensorId,
    /// The `[batch, 1]` input columns in time order.
    pub samples: Vec<TensorId>,
    /// The `[batch, width]` post-step outputs in time order.
    pub states: Vec<TensorId>,
}

/// A request that cannot be lowered within the native Elman contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VectorElmanForwardError {
    /// Batch, step count, width, or parameter lengths are inconsistent.
    InvalidShape,
    /// A requested coefficient is NaN or infinite.
    NonFiniteParameters,
    /// The graph exceeds 64 MiB of logical tensor storage.
    TensorStorageLimit,
    /// The matrix products exceed 32 Mi multiply-add terms.
    WorkLimit,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for VectorElmanForwardError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => output.write_str(
                "expected 1–65,535 rows, 1–64 steps, width 1–16, and matching parameter lengths",
            ),
            Self::NonFiniteParameters => output.write_str("Elman parameters must be finite"),
            Self::TensorStorageLimit => {
                output.write_str("Elman graph exceeds 64 MiB of logical tensor storage")
            }
            Self::WorkLimit => {
                output.write_str("Elman graph exceeds 32 Mi matrix multiply-add terms")
            }
            Self::InvalidGraph(error) => write!(output, "invalid Elman MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for VectorElmanForwardError {}

/// Lower a frozen cell to native F32 operations for a fixed number of steps.
///
/// Select an executor at the call site. Supply finite initial states and
/// samples that keep intermediate arithmetic finite. Native dot-product and
/// activation rounding can vary by executor.
///
/// ```
/// use neural_graph_vm::vector_elman_forward::{
///     build_vector_elman_forward_graph, VectorElmanForwardParameters,
/// };
///
/// let parameters = VectorElmanForwardParameters {
///     input_weights: &[0.75, -0.5],
///     recurrent_weights: &[0.25, -0.5, 0.75, 0.125],
///     biases: &[0.0625, -0.125],
/// };
/// let lowered = build_vector_elman_forward_graph(2, 3, parameters).unwrap();
/// assert_eq!(lowered.samples.len(), 3);
/// assert_eq!(lowered.graph.outputs, lowered.states);
/// ```
pub fn build_vector_elman_forward_graph(
    batch: u32,
    steps: u32,
    parameters: VectorElmanForwardParameters<'_>,
) -> Result<VectorElmanForwardGraph, VectorElmanForwardError> {
    let width = parameters.input_weights.len();
    if !(1..=MAX_BATCH).contains(&batch)
        || !(1..=MAX_STEPS).contains(&steps)
        || !(1..=MAX_WIDTH).contains(&width)
        || parameters.biases.len() != width
        || parameters.recurrent_weights.len() != width * width
    {
        return Err(VectorElmanForwardError::InvalidShape);
    }
    if parameters
        .input_weights
        .iter()
        .chain(parameters.recurrent_weights)
        .chain(parameters.biases)
        .any(|value| !value.is_finite())
    {
        return Err(VectorElmanForwardError::NonFiniteParameters);
    }

    // The initial state and broadcast bias contribute two state matrices.
    // Each time step contributes a sample column and five state matrices.
    // Each frozen parameter has both a literal and a Const result descriptor.
    let (b, t, h) = (u64::from(batch), u64::from(steps), width as u64);
    let elements = b * (t + (5 * t + 2) * h) + 2 * (h * h + 2 * h);
    if elements > MAX_TENSOR_ELEMENTS {
        return Err(VectorElmanForwardError::TensorStorageLimit);
    }
    let matmul_terms = b * t * (h * h + h);
    if matmul_terms > MAX_MATMUL_TERMS {
        return Err(VectorElmanForwardError::WorkLimit);
    }

    let width = width as u32;
    let mut builder = GraphBuilder::new();
    let state_shape = Shape::from(&[batch, width]);
    let initial = builder.input(DType::F32, state_shape.clone());
    let sample_shape = Shape::from(&[batch, 1]);
    let samples: Vec<_> = (0..steps)
        .map(|_| builder.input(DType::F32, sample_shape.clone()))
        .collect();

    let input_weights = constant(&mut builder, &[1, width], parameters.input_weights);
    let recurrent_weights = constant(&mut builder, &[width, width], parameters.recurrent_weights);
    let biases = constant(&mut builder, &[1, width], parameters.biases);
    let bias = builder.broadcast(&biases, state_shape);

    let initial_state = initial.id;
    let mut previous = initial;
    let mut states = Vec::with_capacity(samples.len());
    for sample in &samples {
        // A row of previous state multiplies the source rows of the square
        // weight grid. Each resulting column is one destination channel.
        let from_input = builder.matmul(sample, &input_weights);
        let from_state = builder.matmul(&previous, &recurrent_weights);
        let sum = builder.add(&from_input, &from_state);
        let preactivation = builder.add(&sum, &bias);
        previous = builder.tanh(&preactivation);
        builder.output(&previous);
        states.push(previous.id);
    }

    Ok(VectorElmanForwardGraph {
        graph: builder
            .build()
            .map_err(VectorElmanForwardError::InvalidGraph)?,
        initial_state,
        samples: samples.into_iter().map(|sample| sample.id).collect(),
        states,
    })
}

fn constant(builder: &mut GraphBuilder, dimensions: &[u32], values: &[f32]) -> Tensor {
    builder.constant(
        DType::F32,
        Shape::from(dimensions),
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
    )
}
