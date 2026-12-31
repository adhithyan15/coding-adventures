//! Bounded F32 GRU forward step and caller-seeded adjoint graphs.

use super::gru_forward::{f32_bytes, scalar, sigmoid};
use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

const MAX_AXIS: u32 = 4;
const PRIMAL_INPUT_LIMIT: f32 = 2.0;
const UPSTREAM_SLOT: usize = 2;
const UPSTREAM_NAME: &str = "upstream_hidden";

/// Maximum absolute F32 upstream cotangent admitted by the opt-in encoder.
pub const GRU_STEP_WIDE_COTANGENT_LIMIT: f32 = 67_108_864.0;

const INPUT_NAMES: [&str; 12] = [
    "samples",
    "previous_state",
    UPSTREAM_NAME,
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
const FORWARD_INPUT_NAMES: [&str; 11] = [
    INPUT_NAMES[0],
    INPUT_NAMES[1],
    INPUT_NAMES[3],
    INPUT_NAMES[4],
    INPUT_NAMES[5],
    INPUT_NAMES[6],
    INPUT_NAMES[7],
    INPUT_NAMES[8],
    INPUT_NAMES[9],
    INPUT_NAMES[10],
    INPUT_NAMES[11],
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

/// Per-call inputs for the explicit-state GRU forward step.
#[derive(Clone, Copy, Debug)]
pub struct GruStepForwardInputs<'a> {
    /// Sample rows with input features, shape [B,I].
    pub samples: &'a [f32],
    /// Caller-provided preceding hidden state, shape [B,H].
    pub previous_state: &'a [f32],
    pub reset: GruStepGateInputs<'a>,
    pub update: GruStepGateInputs<'a>,
    pub candidate: GruStepGateInputs<'a>,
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

impl<'a> GruStepInputs<'a> {
    fn blocks(&self) -> [&'a [f32]; 12] {
        [
            self.samples,
            self.previous_state,
            self.upstream_hidden,
            self.reset.input_weights,
            self.reset.recurrent_weights,
            self.reset.biases,
            self.update.input_weights,
            self.update.recurrent_weights,
            self.update.biases,
            self.candidate.input_weights,
            self.candidate.recurrent_weights,
            self.candidate.biases,
        ]
    }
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

/// An input rejected by the opt-in wide cotangent encoder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GruStepWideCotangentError {
    /// The existing extent or primal-domain contract was violated.
    Input(GruStepAdjointsError),
    /// This flattened upstream element exceeds the wide finite domain.
    UpstreamValue { index: usize },
}

impl fmt::Display for GruStepWideCotangentError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input(error) => error.fmt(output),
            Self::UpstreamValue { index } => {
                write!(
                    output,
                    "{UPSTREAM_NAME}[{index}] must be finite with magnitude at most 2^26"
                )
            }
        }
    }
}

impl std::error::Error for GruStepWideCotangentError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Input(error) => Some(error),
            Self::UpstreamValue { .. } => None,
        }
    }
}

/// Immutable forward-only lowering with eleven inputs and a next-state output.
#[derive(Clone, Debug)]
pub struct GruStepForwardGraph {
    graph: Graph,
}

impl GruStepForwardGraph {
    pub fn graph(&self) -> &Graph {
        &self.graph
    }

    pub fn input_bindings(&self) -> [GruStepTensorBinding; 11] {
        input_bindings(&self.graph, FORWARD_INPUT_NAMES)
    }

    pub fn output_binding(&self) -> GruStepTensorBinding {
        GruStepTensorBinding {
            name: OUTPUT_NAMES[0],
            tensor: self.graph.outputs[0],
        }
    }

    /// Validates the whole call before allocating the positional payloads.
    pub fn encode_inputs(
        &self,
        inputs: &GruStepForwardInputs<'_>,
    ) -> Result<[Vec<u8>; 11], GruStepAdjointsError> {
        encode_payloads(
            &self.graph,
            FORWARD_INPUT_NAMES,
            [
                inputs.samples,
                inputs.previous_state,
                inputs.reset.input_weights,
                inputs.reset.recurrent_weights,
                inputs.reset.biases,
                inputs.update.input_weights,
                inputs.update.recurrent_weights,
                inputs.update.biases,
                inputs.candidate.input_weights,
                inputs.candidate.recurrent_weights,
                inputs.candidate.biases,
            ],
            [PRIMAL_INPUT_LIMIT; 11],
        )
    }
}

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
        input_bindings(&self.graph, INPUT_NAMES)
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
        encode_payloads(
            &self.graph,
            INPUT_NAMES,
            inputs.blocks(),
            [PRIMAL_INPUT_LIMIT; 12],
        )
    }

    /// Encodes a finite upstream cotangent through magnitude 2^26.
    /// Primal inputs retain the same extents and finite [-2, 2] domain.
    pub fn encode_inputs_with_wide_cotangent(
        &self,
        inputs: &GruStepInputs<'_>,
    ) -> Result<[Vec<u8>; 12], GruStepWideCotangentError> {
        let mut limits = [PRIMAL_INPUT_LIMIT; 12];
        limits[UPSTREAM_SLOT] = GRU_STEP_WIDE_COTANGENT_LIMIT;
        encode_payloads(&self.graph, INPUT_NAMES, inputs.blocks(), limits).map_err(|error| {
            match error {
                GruStepAdjointsError::InputValue {
                    binding: UPSTREAM_NAME,
                    index,
                } => GruStepWideCotangentError::UpstreamValue { index },
                other => GruStepWideCotangentError::Input(other),
            }
        })
    }
}

fn input_bindings<const N: usize>(
    graph: &Graph,
    names: [&'static str; N],
) -> [GruStepTensorBinding; N] {
    std::array::from_fn(|index| GruStepTensorBinding {
        name: names[index],
        tensor: graph.inputs[index].id,
    })
}

fn encode_payloads<const N: usize>(
    graph: &Graph,
    names: [&'static str; N],
    blocks: [&[f32]; N],
    limits: [f32; N],
) -> Result<[Vec<u8>; N], GruStepAdjointsError> {
    for (((binding, block), tensor), limit) in
        names.into_iter().zip(blocks).zip(&graph.inputs).zip(limits)
    {
        let expected = tensor.shape.numel().expect("bounded GRU step input") as usize;
        if block.len() != expected {
            return Err(GruStepAdjointsError::InputLength {
                binding,
                expected,
                actual: block.len(),
            });
        }
        if let Some(index) = block
            .iter()
            .position(|value| !(-limit..=limit).contains(value))
        {
            return Err(GruStepAdjointsError::InputValue { binding, index });
        }
    }
    Ok(blocks.map(f32_bytes))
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

fn begin_step(
    batch: u32,
    input_width: u32,
    hidden_width: u32,
) -> Result<(GraphBuilder, Tensor, Tensor), GruStepAdjointsError> {
    if ![batch, input_width, hidden_width]
        .into_iter()
        .all(|axis| (1..=MAX_AXIS).contains(&axis))
    {
        return Err(GruStepAdjointsError::InvalidShape);
    }
    let mut builder = GraphBuilder::new();
    let sample = builder.input(DType::F32, Shape::from(&[batch, input_width]));
    let previous = builder.input(DType::F32, Shape::from(&[batch, hidden_width]));
    Ok((builder, sample, previous))
}

fn declare_gates(builder: &mut GraphBuilder, input_width: u32, hidden_width: u32) -> [Gate; 3] {
    std::array::from_fn(|_| Gate {
        input_weights: builder.input(DType::F32, Shape::from(&[input_width, hidden_width])),
        recurrent_weights: builder.input(DType::F32, Shape::from(&[hidden_width, hidden_width])),
        bias: builder.input(DType::F32, Shape::from(&[1, hidden_width])),
    })
}

struct ForwardStep {
    next: Tensor,
    one: Tensor,
    reset_gate: Tensor,
    write_gate: Tensor,
    retained: Tensor,
    reset_state: Tensor,
    new_state: Tensor,
}

fn emit_forward_step(
    builder: &mut GraphBuilder,
    sample: &Tensor,
    previous: &Tensor,
    [reset, update, candidate]: [&Gate; 3],
) -> ForwardStep {
    let zero = scalar(builder, 0.0, &previous.shape);
    let one = scalar(builder, 1.0, &previous.shape);
    let reset_logits = reset.affine(builder, sample, previous);
    let reset_gate = sigmoid(builder, &reset_logits, &zero, &one);
    let update_logits = update.affine(builder, sample, previous);
    let write_gate = sigmoid(builder, &update_logits, &zero, &one);
    let retained = builder.sub(&one, &write_gate);
    let reset_state = builder.mul(&reset_gate, previous);
    let candidate_logits = candidate.affine(builder, sample, &reset_state);
    let new_state = builder.tanh(&candidate_logits);
    let old_part = builder.mul(&retained, previous);
    let new_part = builder.mul(&write_gate, &new_state);
    let next = builder.add(&old_part, &new_part);
    ForwardStep {
        next,
        one,
        reset_gate,
        write_gate,
        retained,
        reset_state,
        new_state,
    }
}

/// Lowers one reset-before, update-as-write GRU forward step with an
/// explicit preceding hidden state. The graph returns only the next state.
pub fn build_gru_step_forward(
    batch: u32,
    input_width: u32,
    hidden_width: u32,
) -> Result<GruStepForwardGraph, GruStepAdjointsError> {
    let (mut builder, sample, previous) = begin_step(batch, input_width, hidden_width)?;
    let [reset, update, candidate] = declare_gates(&mut builder, input_width, hidden_width);
    let forward = emit_forward_step(
        &mut builder,
        &sample,
        &previous,
        [&reset, &update, &candidate],
    );
    builder.output(&forward.next);
    let graph = builder
        .build()
        .map_err(GruStepAdjointsError::InvalidGraph)?;
    Ok(GruStepForwardGraph { graph })
}

/// Lowers a reset-before, update-as-write GRU step with a caller-owned
/// upstream adjoint. Each batch row has its own prior state and input
/// adjoints. Weight and bias adjoints sum the rows.
pub fn build_gru_step_adjoints(
    batch: u32,
    input_width: u32,
    hidden_width: u32,
) -> Result<GruStepAdjointsGraph, GruStepAdjointsError> {
    let (mut builder, sample, previous) = begin_step(batch, input_width, hidden_width)?;
    let upstream = builder.input(DType::F32, previous.shape.clone());
    let [reset, update, candidate] = declare_gates(&mut builder, input_width, hidden_width);
    let ForwardStep {
        next,
        one,
        reset_gate,
        write_gate,
        retained,
        reset_state,
        new_state,
    } = emit_forward_step(
        &mut builder,
        &sample,
        &previous,
        [&reset, &update, &candidate],
    );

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
