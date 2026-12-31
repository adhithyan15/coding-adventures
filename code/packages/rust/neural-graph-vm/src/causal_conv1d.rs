//! Fixed-shape causal dilated Conv1D lowering to native F32 MatrixIR.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

mod gated;
pub use gated::{
    build_gated_causal_conv1d_graph, GatedCausalConv1dGraph, GatedCausalConv1dParameters,
};

const MAX_BATCH: u32 = 256;
const MAX_STEPS: u32 = 32;
const MAX_CHANNELS: u32 = 8;
const MAX_TAPS: u32 = 8;
const MAX_DILATION: u32 = 8;
const MAX_MAGNITUDE: f32 = 32.0;

/// Borrowed coefficients for one frozen causal affine layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CausalConv1dParameters<'a> {
    /// Number of source channels in each sample.
    pub input_channels: u32,
    /// Number of destination channels at each timestep.
    pub output_channels: u32,
    /// Number of taps, including the current sample.
    pub kernel_size: u32,
    /// Positive spacing between taps in timesteps.
    pub dilation: u32,
    /// Row-major [tap, source, destination] weights, oldest tap first.
    pub weights: &'a [f32],
    /// One initial bias per destination channel.
    pub biases: &'a [f32],
}

/// Validated graph and chronological tensor bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CausalConv1dGraph {
    /// Native F32 forward graph with owned constants.
    pub graph: Graph,
    /// One row-major [batch, input channels] input per timestep.
    pub inputs: Vec<TensorId>,
    /// One row-major [batch, output channels] output per timestep.
    pub outputs: Vec<TensorId>,
}

/// Rejected dimensions, coefficients, samples, or MatrixIR graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CausalConv1dError {
    /// A dimension is zero or outside its bounded range.
    InvalidShape,
    /// Weight or bias length differs from the configured dimensions.
    ParameterLength,
    /// A weight or bias is nonfinite or outside [−32, 32].
    ParameterValue,
    /// Sample length differs from batch times steps times input channels.
    InputLength,
    /// A sample is nonfinite or outside [−32, 32].
    InputValue,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for CausalConv1dError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => output.write_str(
                "causal Conv1D requires 1–256 rows, 1–32 steps and 1–8 channels, taps and dilation",
            ),
            Self::ParameterLength => {
                output.write_str("causal Conv1D weight or bias length does not match dimensions")
            }
            Self::ParameterValue => {
                output.write_str("causal Conv1D weights and biases must be finite and in [-32, 32]")
            }
            Self::InputLength => {
                output.write_str("causal Conv1D samples must match the batch, time and channels")
            }
            Self::InputValue => {
                output.write_str("causal Conv1D samples must be finite and in [-32, 32]")
            }
            Self::InvalidGraph(error) => write!(output, "invalid causal Conv1D graph: {error:?}"),
        }
    }
}

impl std::error::Error for CausalConv1dError {}

/// Encode row-major [batch, steps, input channels] F32 as chronological columns.
///
/// Each returned buffer is little-endian and has shape [batch, input channels].
/// Dimensions, sample count and finite [−32, 32] range are validated before encoding.
pub fn encode_causal_conv1d_inputs(
    batch: u32,
    steps: u32,
    input_channels: u32,
    samples: &[f32],
) -> Result<Vec<Vec<u8>>, CausalConv1dError> {
    validate_input_shape(batch, steps, input_channels)?;
    let (batch, steps, channels) = (batch as usize, steps as usize, input_channels as usize);
    if samples.len() != batch * steps * channels {
        return Err(CausalConv1dError::InputLength);
    }
    if !samples.iter().all(in_range) {
        return Err(CausalConv1dError::InputValue);
    }

    let mut columns = Vec::with_capacity(steps);
    for time in 0..steps {
        let mut column = Vec::with_capacity(batch * channels * size_of::<f32>());
        for row in samples.chunks_exact(steps * channels) {
            for sample in &row[time * channels..(time + 1) * channels] {
                column.extend_from_slice(&sample.to_le_bytes());
            }
        }
        columns.push(column);
    }
    Ok(columns)
}

/// Lower a frozen causal affine layer with left-zero padding and stride one.
///
/// Each output begins at its bias, then adds the active tap products from
/// oldest to current. A tap with lag `(kernel_size - 1 - tap) * dilation`
/// reads only input time `time - lag`. Left-padding taps emit no operations.
/// Supply samples using [encode_causal_conv1d_inputs] or the same byte and
/// value contract.
///
/// ```
/// use neural_graph_vm::causal_conv1d::{
///     build_causal_conv1d_graph, encode_causal_conv1d_inputs, CausalConv1dParameters,
/// };
/// let weights = CausalConv1dParameters {
///     input_channels: 1, output_channels: 1, kernel_size: 2, dilation: 2,
///     weights: &[0.5, 1.0], biases: &[0.0],
/// };
/// let layer = build_causal_conv1d_graph(1, 3, &weights).unwrap();
/// let columns = encode_causal_conv1d_inputs(1, 3, 1, &[1.0, 0.0, 2.0]).unwrap();
/// let outputs = matrix_cpu::run_graph_on_cpu(&layer.graph, &columns).unwrap();
/// assert_eq!(outputs[2], 2.5_f32.to_le_bytes());
/// ```
pub fn build_causal_conv1d_graph(
    batch: u32,
    steps: u32,
    parameters: &CausalConv1dParameters<'_>,
) -> Result<CausalConv1dGraph, CausalConv1dError> {
    validate_affine_parameters(batch, steps, parameters)?;
    let mut builder = GraphBuilder::new();
    let samples = time_inputs(&mut builder, batch, steps, parameters.input_channels);
    let affine = lower_causal_affine(&mut builder, &samples, batch, parameters);
    let outputs = affine
        .iter()
        .map(|output| {
            builder.output(output);
            output.id
        })
        .collect();
    Ok(CausalConv1dGraph {
        graph: builder.build().map_err(CausalConv1dError::InvalidGraph)?,
        inputs: samples.into_iter().map(|sample| sample.id).collect(),
        outputs,
    })
}

fn validate_affine_parameters(
    batch: u32,
    steps: u32,
    parameters: &CausalConv1dParameters<'_>,
) -> Result<(), CausalConv1dError> {
    let CausalConv1dParameters {
        input_channels,
        output_channels,
        kernel_size,
        dilation,
        weights,
        biases,
    } = *parameters;
    validate_input_shape(batch, steps, input_channels)?;
    if !(1..=MAX_CHANNELS).contains(&output_channels)
        || !(1..=MAX_TAPS).contains(&kernel_size)
        || !(1..=MAX_DILATION).contains(&dilation)
    {
        return Err(CausalConv1dError::InvalidShape);
    }
    let tap_words = (input_channels * output_channels) as usize;
    if weights.len() != kernel_size as usize * tap_words || biases.len() != output_channels as usize
    {
        return Err(CausalConv1dError::ParameterLength);
    }
    if !weights.iter().chain(biases).all(in_range) {
        return Err(CausalConv1dError::ParameterValue);
    }

    Ok(())
}

fn validate_input_shape(
    batch: u32,
    steps: u32,
    input_channels: u32,
) -> Result<(), CausalConv1dError> {
    if (1..=MAX_BATCH).contains(&batch)
        && (1..=MAX_STEPS).contains(&steps)
        && (1..=MAX_CHANNELS).contains(&input_channels)
    {
        Ok(())
    } else {
        Err(CausalConv1dError::InvalidShape)
    }
}

fn in_range(value: &f32) -> bool {
    (-MAX_MAGNITUDE..=MAX_MAGNITUDE).contains(value)
}

fn constant(builder: &mut GraphBuilder, dimensions: &[u32], values: &[f32]) -> Tensor {
    let bytes = values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    builder.constant(DType::F32, Shape::from(dimensions), bytes)
}

fn time_inputs(builder: &mut GraphBuilder, batch: u32, steps: u32, channels: u32) -> Vec<Tensor> {
    let shape = Shape::from(&[batch, channels]);
    (0..steps)
        .map(|_| builder.input(DType::F32, shape.clone()))
        .collect()
}

fn lower_causal_affine(
    builder: &mut GraphBuilder,
    samples: &[Tensor],
    batch: u32,
    parameters: &CausalConv1dParameters<'_>,
) -> Vec<Tensor> {
    let CausalConv1dParameters {
        input_channels,
        output_channels,
        kernel_size,
        dilation,
        weights,
        biases,
    } = *parameters;
    let tap_words = (input_channels * output_channels) as usize;
    let steps = samples.len() as u32;
    let first_tap = (kernel_size - 1).saturating_sub((steps - 1) / dilation);
    let kernels: Vec<_> = weights[first_tap as usize * tap_words..]
        .chunks_exact(tap_words)
        .map(|tap| constant(builder, &[input_channels, output_channels], tap))
        .collect();
    let batched_biases = biases.repeat(batch as usize);
    let bias = constant(builder, &[batch, output_channels], &batched_biases);

    let mut outputs = Vec::with_capacity(samples.len());
    for time in 0..steps as usize {
        let mut output = bias.clone();
        for (offset, kernel) in kernels.iter().enumerate() {
            let lag = (kernels.len() - 1 - offset) * dilation as usize;
            if let Some(source) = time.checked_sub(lag) {
                let projected = builder.matmul(&samples[source], kernel);
                output = builder.add(&output, &projected);
            }
        }
        outputs.push(output);
    }
    outputs
}
