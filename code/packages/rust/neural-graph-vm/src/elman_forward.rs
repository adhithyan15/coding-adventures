//! Fixed-step scalar tanh Elman forward lowering and state bindings.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 65_535;
const MAX_STEPS: u32 = 64;
const MAX_TENSOR_ELEMENTS: u64 = 16 * 1024 * 1024;

/// Frozen F32 parameters reused at every step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElmanParameters {
    /// Multiplier for the current sample.
    pub input_weight: f32,
    /// Multiplier for the preceding state.
    pub recurrent_weight: f32,
    /// Offset added before tanh.
    pub bias: f32,
}

/// The graph and its time-ordered column bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElmanForwardGraph {
    /// Validated MatrixIR graph with F32 column inputs and outputs.
    pub graph: Graph,
    /// First input column, holding the explicit state before the first step.
    pub initial_state: TensorId,
    /// Subsequent input columns, ordered from the first sample to the last.
    pub samples: Vec<TensorId>,
    /// Post-step output columns. The final state is the last entry.
    pub states: Vec<TensorId>,
}

/// A scalar Elman request that cannot be lowered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElmanForwardError {
    /// The batch or step count lies outside its positive, bounded range.
    InvalidShape,
    /// The input weight, recurrent weight, and bias must be finite.
    NonFiniteParameters,
    /// The graph would require more than 64 MiB of logical tensor storage.
    TensorStorageLimit,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for ElmanForwardError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => output.write_str("expected 1–65,535 rows and 1–64 steps"),
            Self::NonFiniteParameters => output.write_str("Elman parameters must be finite"),
            Self::TensorStorageLimit => {
                output.write_str("Elman graph exceeds 64 MiB of logical tensor storage")
            }
            Self::InvalidGraph(error) => write!(output, "invalid Elman MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for ElmanForwardError {}

/// Build one batched, fixed-step tanh recurrence with F32 state readback.
///
/// Every tensor supplied by the caller is a `[batch, 1]` column, with the
/// initial state first and sample columns in time order. Each post-step
/// state is an output column. Supply finite runtime values that keep the
/// separate products, ordered additions, and activation finite.
///
/// The graph owns the frozen parameter bytes. Callers select the executor.
///
/// ```
/// use neural_graph_vm::elman_forward::{build_elman_forward_graph, ElmanParameters};
///
/// let parameters = ElmanParameters { input_weight: 0.75, recurrent_weight: 0.5, bias: 0.1 };
/// let lowered = build_elman_forward_graph(2, 3, parameters).unwrap();
/// assert_eq!(lowered.samples.len(), 3);
/// assert_eq!(lowered.graph.outputs, lowered.states);
/// ```
pub fn build_elman_forward_graph(
    batch: u32,
    steps: u32,
    parameters: ElmanParameters,
) -> Result<ElmanForwardGraph, ElmanForwardError> {
    if !(1..=MAX_BATCH).contains(&batch) || !(1..=MAX_STEPS).contains(&steps) {
        return Err(ElmanForwardError::InvalidShape);
    }
    if [
        parameters.input_weight,
        parameters.recurrent_weight,
        parameters.bias,
    ]
    .into_iter()
    .any(|value| !value.is_finite())
    {
        return Err(ElmanForwardError::NonFiniteParameters);
    }
    // Each step contributes a sample column and five result columns.
    // The initial state and three broadcasts add four columns, then
    // each parameter contributes both its literal and Const result.
    let elements = (6 * u64::from(steps) + 4) * u64::from(batch) + 6;
    if elements > MAX_TENSOR_ELEMENTS {
        return Err(ElmanForwardError::TensorStorageLimit);
    }

    let mut builder = GraphBuilder::new();
    let shape = Shape::from(&[batch, 1]);
    let initial_state = builder.input(DType::F32, shape.clone());
    let samples: Vec<_> = (0..steps)
        .map(|_| builder.input(DType::F32, shape.clone()))
        .collect();

    let input_weight = scalar_column(&mut builder, &shape, parameters.input_weight);
    let recurrent_weight = scalar_column(&mut builder, &shape, parameters.recurrent_weight);
    let bias = scalar_column(&mut builder, &shape, parameters.bias);
    let initial_id = initial_state.id;
    let mut previous = initial_state;
    let mut states = Vec::with_capacity(samples.len());
    for sample in &samples {
        let input_term = builder.mul(sample, &input_weight);
        let recurrent_term = builder.mul(&previous, &recurrent_weight);
        let sum = builder.add(&input_term, &recurrent_term);
        let preactivation = builder.add(&sum, &bias);
        previous = builder.tanh(&preactivation);
        builder.output(&previous);
        states.push(previous.id);
    }

    Ok(ElmanForwardGraph {
        graph: builder.build().map_err(ElmanForwardError::InvalidGraph)?,
        initial_state: initial_id,
        samples: samples.into_iter().map(|sample| sample.id).collect(),
        states,
    })
}

fn scalar_column(builder: &mut GraphBuilder, shape: &Shape, value: f32) -> Tensor {
    let literal = builder.constant(
        DType::F32,
        Shape::from(&[1, 1]),
        value.to_le_bytes().to_vec(),
    );
    builder.broadcast(&literal, shape.clone())
}
