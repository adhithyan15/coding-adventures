//! Bounded F32 MatrixIR forward states and shared Elman adjoints.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 4;
const MAX_STEPS: u32 = 8;
const MAX_WIDTH: u32 = 4;
const LIMIT: f32 = 32.0;

/// Static shape of the scalar-input vector tanh recurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElmanAdjointShape {
    /// Independent sequences, from one through four.
    pub batch: u32,
    /// Samples in each sequence, from one through eight.
    pub steps: u32,
    /// Hidden state coordinates, from one through four.
    pub width: u32,
}

/// Borrowed shared parameters. Construction copies their graph representation.
#[derive(Clone, Copy, Debug)]
pub struct ElmanAdjointParameters<'a> {
    /// One input weight per hidden destination coordinate.
    pub input_weights: &'a [f32],
    /// Row-major recurrent matrix, source coordinate first.
    pub recurrent_weights: &'a [f32],
    /// One bias per hidden destination coordinate.
    pub biases: &'a [f32],
}

/// The lowered graph and its input and output tensor IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElmanAdjointsGraph {
    /// Owned F32 forward and adjoint graph.
    pub graph: Graph,
    /// Explicit initial state, shape `[B,H]`.
    pub initial: TensorId,
    /// Dynamic scalar sample columns, each `[B,1]`, in time order.
    pub samples: Vec<TensorId>,
    /// Cotangent for the final state, shape `[B,H]`.
    pub cotangent: TensorId,
    /// Final forward state, shape `[B,H]`.
    pub final_state: TensorId,
    /// Derivatives in the same time order and shape as the samples.
    pub d_inputs: Vec<TensorId>,
    /// Initial-state derivatives, shape `[B,H]`.
    pub d_initial: TensorId,
    /// Shared input-weight derivatives, shape `[1,H]`.
    pub d_input_weights: TensorId,
    /// Shared recurrent-weight derivatives, shape `[H,H]`.
    pub d_recurrent_weights: TensorId,
    /// Shared bias derivatives, shape `[H]`.
    pub d_bias: TensorId,
}

/// Invalid shape, model data, input payload, or generated MatrixIR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElmanAdjointsError {
    /// A dimension is outside the fixed implementation bounds.
    Shape,
    /// A shared parameter slice has the wrong length.
    ParameterLength,
    /// A shared parameter is not finite or lies outside [-32, 32].
    ParameterValue,
    /// An initial, sequence, or cotangent slice has the wrong length.
    InputLength,
    /// An input value is not finite or lies outside [-32, 32].
    InputValue,
    /// MatrixIR refused the generated graph.
    Graph(IrError),
}

impl fmt::Display for ElmanAdjointsError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "Elman adjoints {self:?}")
    }
}

impl std::error::Error for ElmanAdjointsError {}

impl ElmanAdjointShape {
    fn validate(self) -> Result<(), ElmanAdjointsError> {
        if (1..=MAX_BATCH).contains(&self.batch)
            && (1..=MAX_STEPS).contains(&self.steps)
            && (1..=MAX_WIDTH).contains(&self.width)
        {
            Ok(())
        } else {
            Err(ElmanAdjointsError::Shape)
        }
    }
}

fn admitted(rows: [&[f32]; 3]) -> bool {
    rows.into_iter()
        .flatten()
        .all(|value| (-LIMIT..=LIMIT).contains(value))
}

fn f32_le(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn constant(builder: &mut GraphBuilder, shape: [u32; 2], values: &[f32]) -> Tensor {
    builder.constant(DType::F32, Shape::from(&shape), f32_le(values))
}

/// Validate and encode the initial row, one input column per time step,
/// and the final-state cotangent, in graph input order.
///
/// The sequence slice is row-major `[B,T]`. Raw graph callers must enforce
/// the same payload lengths and finite range.
pub fn encode_elman_adjoint_inputs(
    shape: ElmanAdjointShape,
    initial: &[f32],
    sequence: &[f32],
    cotangent: &[f32],
) -> Result<Vec<Vec<u8>>, ElmanAdjointsError> {
    shape.validate()?;
    let state_values = (shape.batch * shape.width) as usize;
    let steps = shape.steps as usize;
    if initial.len() != state_values
        || sequence.len() != shape.batch as usize * steps
        || cotangent.len() != state_values
    {
        return Err(ElmanAdjointsError::InputLength);
    }
    if !admitted([initial, sequence, cotangent]) {
        return Err(ElmanAdjointsError::InputValue);
    }

    let mut inputs = Vec::with_capacity(steps + 2);
    inputs.push(f32_le(initial));
    for step in 0..steps {
        // Read one column while the caller retains its batch-major layout.
        let bytes = sequence
            .iter()
            .skip(step)
            .step_by(steps)
            .flat_map(|value| value.to_le_bytes())
            .collect();
        inputs.push(bytes);
    }
    inputs.push(f32_le(cotangent));
    Ok(inputs)
}

/// Build the fixed-step tanh derivative graph for a supplied final cotangent.
///
/// All parameter gradients accumulate in reverse time. MatrixIR owns the
/// original parameters and transposed literals used by the input adjoints.
pub fn build_elman_adjoints_graph(
    shape: ElmanAdjointShape,
    parameters: ElmanAdjointParameters<'_>,
) -> Result<ElmanAdjointsGraph, ElmanAdjointsError> {
    shape.validate()?;
    let ElmanAdjointShape {
        batch,
        steps,
        width,
    } = shape;
    let ElmanAdjointParameters {
        input_weights,
        recurrent_weights,
        biases,
    } = parameters;
    if input_weights.len() != width as usize
        || recurrent_weights.len() != (width * width) as usize
        || biases.len() != width as usize
    {
        return Err(ElmanAdjointsError::ParameterLength);
    }
    if !admitted([input_weights, recurrent_weights, biases]) {
        return Err(ElmanAdjointsError::ParameterValue);
    }

    let mut builder = GraphBuilder::new();
    let state_shape = Shape::from(&[batch, width]);
    let initial = builder.input(DType::F32, state_shape.clone());
    let samples: Vec<_> = (0..steps)
        .map(|_| builder.input(DType::F32, Shape::from(&[batch, 1])))
        .collect();
    let cotangent = builder.input(DType::F32, state_shape.clone());

    let wx = constant(&mut builder, [1, width], input_weights);
    let wr = constant(&mut builder, [width, width], recurrent_weights);
    let wx_t = constant(&mut builder, [width, 1], input_weights);
    let size = width as usize;
    let transposed: Vec<_> = (0..size)
        .flat_map(|destination| {
            (0..size).map(move |source| recurrent_weights[source * size + destination])
        })
        .collect();
    let wr_t = constant(&mut builder, [width, width], &transposed);
    let bias = constant(&mut builder, [1, width], biases);
    let bias = builder.broadcast(&bias, state_shape);
    let ones = constant(
        &mut builder,
        [batch, width],
        &vec![1.0; (batch * width) as usize],
    );

    // states[0] is h0, so states[t] is the preceding state for sample t.
    let mut states = vec![initial.clone()];
    for sample in &samples {
        let preceding = states.last().expect("the initial state was declared");
        let drive = builder.matmul(sample, &wx);
        let feedback = builder.matmul(preceding, &wr);
        let raw = builder.add(&drive, &feedback);
        let biased = builder.add(&raw, &bias);
        states.push(builder.tanh(&biased));
    }
    let final_state = states.last().expect("the initial state was declared");

    let mut carry = cotangent.clone();
    let mut d_inputs = Vec::with_capacity(steps as usize);
    let mut shared = None;
    for (step, sample) in samples.iter().enumerate().rev() {
        let square = builder.mul(&states[step + 1], &states[step + 1]);
        let slope = builder.sub(&ones, &square);
        let delta = builder.mul(&carry, &slope);
        d_inputs.push(builder.matmul(&delta, &wx_t));
        carry = builder.matmul(&delta, &wr_t);

        let input_t = builder.transpose(sample, vec![1, 0]);
        let state_t = builder.transpose(&states[step], vec![1, 0]);
        let d_wx = builder.matmul(&input_t, &delta);
        let d_wr = builder.matmul(&state_t, &delta);
        let d_bias = builder.reduce_sum(&delta, vec![0], false);
        shared = Some(match shared {
            None => (d_wx, d_wr, d_bias),
            Some((wx_sum, wr_sum, bias_sum)) => (
                builder.add(&wx_sum, &d_wx),
                builder.add(&wr_sum, &d_wr),
                builder.add(&bias_sum, &d_bias),
            ),
        });
    }
    let (d_wx, d_wr, d_bias) = shared.expect("positive sequence length was validated");
    d_inputs.reverse();
    builder.output(final_state);
    for input in &d_inputs {
        builder.output(input);
    }
    for output in [&carry, &d_wx, &d_wr, &d_bias] {
        builder.output(output);
    }

    let graph = builder.build().map_err(ElmanAdjointsError::Graph)?;
    Ok(ElmanAdjointsGraph {
        graph,
        initial: initial.id,
        samples: samples.iter().map(|sample| sample.id).collect(),
        cotangent: cotangent.id,
        final_state: final_state.id,
        d_inputs: d_inputs.iter().map(|input| input.id).collect(),
        d_initial: carry.id,
        d_input_weights: d_wx.id,
        d_recurrent_weights: d_wr.id,
        d_bias: d_bias.id,
    })
}
