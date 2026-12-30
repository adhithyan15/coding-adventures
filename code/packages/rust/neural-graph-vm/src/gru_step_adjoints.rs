//! Bounded F32 GRU step and its caller-seeded vector–Jacobian product.

use super::gru_forward::{f32_bytes, scalar, sigmoid};
use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_AXIS: u32 = 4;
const INPUT_NAMES: [&str; 12] = [
    "samples",
    "previous_state",
    "upstream_hidden",
    "reset_input_weights",
    "reset_recurrent_weights",
    "reset_bias",
    "update_input_weights",
    "update_recurrent_weights",
    "update_bias",
    "candidate_input_weights",
    "candidate_recurrent_weights",
    "candidate_bias",
];
const OUTPUT_NAMES: [&str; 12] = [
    "next_state",
    "input_adjoint",
    "previous_state_adjoint",
    "reset_input_weight_adjoint",
    "reset_recurrent_weight_adjoint",
    "reset_bias_adjoint",
    "update_input_weight_adjoint",
    "update_recurrent_weight_adjoint",
    "update_bias_adjoint",
    "candidate_input_weight_adjoint",
    "candidate_recurrent_weight_adjoint",
    "candidate_bias_adjoint",
];

/// Borrowed row-major coefficients for one gate.
#[derive(Clone, Copy, Debug)]
pub struct GruStepGateInputs<'a> {
    /// Source input × destination hidden, shape [I,H].
    pub input_weights: &'a [f32],
    /// Source hidden × destination hidden, shape [H,H].
    pub recurrent_weights: &'a [f32],
    /// One coefficient per destination, shape [1,H].
    pub biases: &'a [f32],
}

/// Per-call inputs for a one-step GRU forward and adjoint evaluation.
#[derive(Clone, Copy, Debug)]
pub struct GruStepInputs<'a> {
    /// Sample rows with input features, shape [B,I].
    pub samples: &'a [f32],
    /// Caller-provided preceding hidden state, shape [B,H].
    pub previous_state: &'a [f32],
    /// Adjoint with respect to the next hidden state, shape [B,H].
    pub upstream_hidden: &'a [f32],
    pub reset: GruStepGateInputs<'a>,
    pub update: GruStepGateInputs<'a>,
    pub candidate: GruStepGateInputs<'a>,
}

/// A caller-visible name and the corresponding MatrixIR tensor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GruStepTensorBinding {
    pub name: &'static str,
    pub tensor: TensorId,
}

/// Invalid graph dimensions or a misbound input payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GruStepAdjointsError {
    InvalidShape,
    InputLength {
        binding: &'static str,
        expected: usize,
        actual: usize,
    },
    InputValue {
        binding: &'static str,
        index: usize,
    },
    InvalidGraph(IrError),
}

impl fmt::Display for GruStepAdjointsError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => output.write_str("GRU step batch and widths must be in 1..=4"),
            Self::InputLength {
                binding,
                expected,
                actual,
            } => {
                write!(output, "{binding} has {actual} values, expected {expected}")
            }
            Self::InputValue { binding, index } => {
                write!(output, "{binding}[{index}] must be finite and in [-2, 2]")
            }
            Self::InvalidGraph(error) => {
                write!(output, "invalid GRU step MatrixIR graph: {error:?}")
            }
        }
    }
}

impl std::error::Error for GruStepAdjointsError {}

/// Immutable lowering with an ordered input and output binding contract.
#[derive(Clone, Debug)]
pub struct GruStepAdjointsGraph {
    graph: Graph,
}

impl GruStepAdjointsGraph {
    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn input_bindings(&self) -> [GruStepTensorBinding; 12] {
        std::array::from_fn(|index| GruStepTensorBinding {
            name: INPUT_NAMES[index],
            tensor: self.graph.inputs[index].id,
        })
    }

    pub fn output_bindings(&self) -> [GruStepTensorBinding; 12] {
        std::array::from_fn(|index| GruStepTensorBinding {
            name: OUTPUT_NAMES[index],
            tensor: self.graph.outputs[index],
        })
    }

    /// Validates the whole call before allocating the positional payloads.
    pub fn encode_inputs(
        &self,
        inputs: &GruStepInputs<'_>,
    ) -> Result<[Vec<u8>; 12], GruStepAdjointsError> {
        let blocks = [
            inputs.samples,
            inputs.previous_state,
            inputs.upstream_hidden,
            inputs.reset.input_weights,
            inputs.reset.recurrent_weights,
            inputs.reset.biases,
            inputs.update.input_weights,
            inputs.update.recurrent_weights,
            inputs.update.biases,
            inputs.candidate.input_weights,
            inputs.candidate.recurrent_weights,
            inputs.candidate.biases,
        ];
        for ((binding, block), tensor) in
            INPUT_NAMES.into_iter().zip(blocks).zip(&self.graph.inputs)
        {
            let expected = tensor.shape.numel().expect("bounded GRU step input") as usize;
            if block.len() != expected {
                return Err(GruStepAdjointsError::InputLength {
                    binding,
                    expected,
                    actual: block.len(),
                });
            }
            if let Some(index) = block.iter().position(|value| !(-2.0..=2.0).contains(value)) {
                return Err(GruStepAdjointsError::InputValue { binding, index });
            }
        }
        Ok(blocks.map(f32_bytes))
    }
}

struct Gate {
    input_weights: Tensor,
    recurrent_weights: Tensor,
    bias: Tensor,
}

impl Gate {
    fn affine(&self, builder: &mut GraphBuilder, sample: &Tensor, state: &Tensor) -> Tensor {
        let from_input = builder.matmul(sample, &self.input_weights);
        let from_state = builder.matmul(state, &self.recurrent_weights);
        let sum = builder.add(&from_input, &from_state);
        let bias = builder.broadcast(&self.bias, state.shape.clone());
        builder.add(&sum, &bias)
    }

    fn reverse(
        &self,
        builder: &mut GraphBuilder,
        input_transposed: &Tensor,
        source_transposed: &Tensor,
        delta: &Tensor,
    ) -> GateAdjoints {
        let recurrent_transposed = builder.transpose(&self.recurrent_weights, vec![1, 0]);
        let weights_transposed = builder.transpose(&self.input_weights, vec![1, 0]);
        GateAdjoints {
            input: builder.matmul(delta, &weights_transposed),
            source: builder.matmul(delta, &recurrent_transposed),
            parameters: [
                builder.matmul(input_transposed, delta),
                builder.matmul(source_transposed, delta),
                builder.reduce_sum(delta, vec![0], true),
            ],
        }
    }
}

struct GateAdjoints {
    input: Tensor,
    source: Tensor,
    parameters: [Tensor; 3],
}

/// Lowers a reset-before, update-as-write GRU step with a caller-owned
/// upstream adjoint. Each batch row has its own prior state and input
/// adjoints. Weight and bias adjoints sum the rows.
pub fn build_gru_step_adjoints(
    batch: u32,
    input_width: u32,
    hidden_width: u32,
) -> Result<GruStepAdjointsGraph, GruStepAdjointsError> {
    if ![batch, input_width, hidden_width]
        .into_iter()
        .all(|axis| (1..=MAX_AXIS).contains(&axis))
    {
        return Err(GruStepAdjointsError::InvalidShape);
    }
    let mut builder = GraphBuilder::new();
    let state_shape = Shape::from(&[batch, hidden_width]);
    let sample = builder.input(DType::F32, Shape::from(&[batch, input_width]));
    let previous = builder.input(DType::F32, state_shape.clone());
    let upstream = builder.input(DType::F32, state_shape.clone());
    let [reset, update, candidate] = std::array::from_fn(|_| Gate {
        input_weights: builder.input(DType::F32, Shape::from(&[input_width, hidden_width])),
        recurrent_weights: builder.input(DType::F32, Shape::from(&[hidden_width, hidden_width])),
        bias: builder.input(DType::F32, Shape::from(&[1, hidden_width])),
    });
    let zero = scalar(&mut builder, 0.0, &state_shape);
    let one = scalar(&mut builder, 1.0, &state_shape);

    let reset_logits = reset.affine(&mut builder, &sample, &previous);
    let reset_gate = sigmoid(&mut builder, &reset_logits, &zero, &one);
    let update_logits = update.affine(&mut builder, &sample, &previous);
    let write_gate = sigmoid(&mut builder, &update_logits, &zero, &one);
    let retained = builder.sub(&one, &write_gate);
    let reset_state = builder.mul(&reset_gate, &previous);
    let candidate_logits = candidate.affine(&mut builder, &sample, &reset_state);
    let new_state = builder.tanh(&candidate_logits);
    let old_part = builder.mul(&retained, &previous);
    let new_part = builder.mul(&write_gate, &new_state);
    let next = builder.add(&old_part, &new_part);

    let sample_transposed = builder.transpose(&sample, vec![1, 0]);
    let previous_transposed = builder.transpose(&previous, vec![1, 0]);
    let reset_state_transposed = builder.transpose(&reset_state, vec![1, 0]);

    let squared = builder.mul(&new_state, &new_state);
    let tanh_slope = builder.sub(&one, &squared);
    let candidate_delta = builder.mul(&upstream, &write_gate);
    let candidate_delta = builder.mul(&candidate_delta, &tanh_slope);
    let candidate_adjoint = candidate.reverse(
        &mut builder,
        &sample_transposed,
        &reset_state_transposed,
        &candidate_delta,
    );

    let replacement = builder.sub(&new_state, &previous);
    let update_delta = builder.mul(&upstream, &replacement);
    let update_delta = builder.mul(&update_delta, &write_gate);
    let update_delta = builder.mul(&update_delta, &retained);
    let update_adjoint = update.reverse(
        &mut builder,
        &sample_transposed,
        &previous_transposed,
        &update_delta,
    );

    let one_minus_reset = builder.sub(&one, &reset_gate);
    let reset_delta = builder.mul(&candidate_adjoint.source, &previous);
    let reset_delta = builder.mul(&reset_delta, &reset_gate);
    let reset_delta = builder.mul(&reset_delta, &one_minus_reset);
    let reset_adjoint = reset.reverse(
        &mut builder,
        &sample_transposed,
        &previous_transposed,
        &reset_delta,
    );

    let input_adjoint = builder.add(&candidate_adjoint.input, &reset_adjoint.input);
    let input_adjoint = builder.add(&input_adjoint, &update_adjoint.input);
    let direct = builder.mul(&upstream, &retained);
    let from_candidate = builder.mul(&candidate_adjoint.source, &reset_gate);
    let previous_adjoint = builder.add(&direct, &from_candidate);
    let previous_adjoint = builder.add(&previous_adjoint, &reset_adjoint.source);
    let previous_adjoint = builder.add(&previous_adjoint, &update_adjoint.source);

    for output in [next, input_adjoint, previous_adjoint]
        .into_iter()
        .chain(reset_adjoint.parameters)
        .chain(update_adjoint.parameters)
        .chain(candidate_adjoint.parameters)
    {
        builder.output(&output);
    }

    let graph = builder
        .build()
        .map_err(GruStepAdjointsError::InvalidGraph)?;
    Ok(GruStepAdjointsGraph { graph })
}
