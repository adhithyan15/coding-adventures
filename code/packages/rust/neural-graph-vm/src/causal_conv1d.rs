//! Fixed-shape causal dilated Conv1D lowering to native F32 MatrixIR.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor, TensorId};
use std::fmt;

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

/// One input and one output, each with time-major packed rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackedCausalConv1dGraph {
    /// Native F32 forward graph with owned constants.
    pub graph: Graph,
    /// Row-major [steps * batch, input channels] input.
    pub input: TensorId,
    /// Row-major [steps * batch, output channels] output.
    pub output: TensorId,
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
    validate_samples(batch, steps, input_channels, samples)?;
    let mut columns = Vec::with_capacity(steps as usize);
    for time in 0..steps {
        let mut column = Vec::with_capacity((batch * input_channels) as usize * size_of::<f32>());
        column.extend(column_bytes(samples, steps, input_channels, time));
        columns.push(column);
    }
    Ok(columns)
}

/// Encode row-major [batch, steps, input channels] as one little-endian F32
/// tensor of shape [steps * batch, input channels].
///
/// Row `time * batch + example` holds that example's sample at that time.
/// Shares the shape and value admission of [encode_causal_conv1d_inputs].
pub fn encode_packed_causal_conv1d_inputs(
    batch: u32,
    steps: u32,
    input_channels: u32,
    samples: &[f32],
) -> Result<Vec<u8>, CausalConv1dError> {
    validate_samples(batch, steps, input_channels, samples)?;
    let mut packed = Vec::with_capacity(size_of_val(samples));
    for time in 0..steps {
        packed.extend(column_bytes(samples, steps, input_channels, time));
    }
    Ok(packed)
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
    let CausalConv1dParameters {
        input_channels,
        output_channels,
        kernel_size,
        dilation,
        weights,
        biases,
    } = *parameters;
    validate_parameters(batch, steps, parameters)?;
    let tap_words = (input_channels * output_channels) as usize;

    let mut builder = GraphBuilder::new();
    let sample_shape = Shape::from(&[batch, input_channels]);
    let samples: Vec<_> = (0..steps)
        .map(|_| builder.input(DType::F32, sample_shape.clone()))
        .collect();
    let first_tap = (kernel_size - 1).saturating_sub((steps - 1) / dilation);
    let kernels: Vec<_> = weights[first_tap as usize * tap_words..]
        .chunks_exact(tap_words)
        .map(|tap| constant(&mut builder, &[input_channels, output_channels], tap))
        .collect();
    let batched_biases = biases.repeat(batch as usize);
    let bias = constant(&mut builder, &[batch, output_channels], &batched_biases);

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
        builder.output(&output);
        outputs.push(output.id);
    }
    Ok(CausalConv1dGraph {
        graph: builder.build().map_err(CausalConv1dError::InvalidGraph)?,
        inputs: samples.into_iter().map(|sample| sample.id).collect(),
        outputs,
    })
}

/// Lower an affine layer using one packed time-major input and output.
///
/// Supply input rows using [encode_packed_causal_conv1d_inputs]. The output
/// uses the same timestep/example order, with the configured output channels.
///
/// ```
/// use neural_graph_vm::causal_conv1d::{
///     build_packed_causal_conv1d_graph, encode_packed_causal_conv1d_inputs, CausalConv1dParameters,
/// };
/// let layer = build_packed_causal_conv1d_graph(2, 2, &CausalConv1dParameters {
///     input_channels: 1, output_channels: 1, kernel_size: 2, dilation: 1,
///     weights: &[2.0, 1.0], biases: &[0.0],
/// }).unwrap();
/// let packed = encode_packed_causal_conv1d_inputs(2, 2, 1, &[1.0, 3.0, 2.0, 4.0]).unwrap();
/// let result = matrix_cpu::run_graph_on_cpu(&layer.graph, &[packed]).unwrap();
/// let expected: Vec<_> = [1.0_f32, 2.0, 5.0, 8.0].into_iter().flat_map(f32::to_le_bytes).collect();
/// assert_eq!(result, [expected]);
/// ```
pub fn build_packed_causal_conv1d_graph(
    batch: u32,
    steps: u32,
    parameters: &CausalConv1dParameters<'_>,
) -> Result<PackedCausalConv1dGraph, CausalConv1dError> {
    validate_parameters(batch, steps, parameters)?;
    let mut builder = GraphBuilder::new();
    let input = builder.input(
        DType::F32,
        Shape::from(&[steps * batch, parameters.input_channels]),
    );
    let output = lower_packed(&mut builder, &input, batch, steps, parameters);
    builder.output(&output);
    Ok(PackedCausalConv1dGraph {
        graph: builder.build().map_err(CausalConv1dError::InvalidGraph)?,
        input: input.id,
        output: output.id,
    })
}

/// Append the packed affine layer to an existing graph.
///
/// The input is a tensor from `builder` with F32 shape
/// [steps * batch, input channels] in time-major order. The returned tensor
/// uses the same row order. Sample values must obey the finite [−32, 32]
/// contract even when an earlier graph operation produces them.
pub fn append_packed_causal_conv1d(
    builder: &mut GraphBuilder,
    input: &Tensor,
    batch: u32,
    steps: u32,
    parameters: &CausalConv1dParameters<'_>,
) -> Result<Tensor, CausalConv1dError> {
    validate_parameters(batch, steps, parameters)?;
    if input.dtype != DType::F32
        || input.shape != Shape::from(&[steps * batch, parameters.input_channels])
    {
        return Err(CausalConv1dError::InvalidShape);
    }
    Ok(lower_packed(builder, input, batch, steps, parameters))
}

fn lower_packed(
    builder: &mut GraphBuilder,
    input: &Tensor,
    batch: u32,
    steps: u32,
    parameters: &CausalConv1dParameters<'_>,
) -> Tensor {
    let CausalConv1dParameters {
        input_channels,
        output_channels,
        kernel_size,
        dilation,
        weights,
        biases,
    } = *parameters;
    let rows = steps * batch;
    let bias = constant(builder, &[1, output_channels], biases);
    let mut accumulator = builder.broadcast(&bias, Shape::from(&[rows, output_channels]));
    let tap_words = (input_channels * output_channels) as usize;
    let first_tap = (kernel_size - 1).saturating_sub((steps - 1) / dilation);

    for (tap, weights) in weights
        .chunks_exact(tap_words)
        .enumerate()
        .skip(first_tap as usize)
    {
        let delay_rows = (kernel_size - 1 - tap as u32) * dilation * batch;
        let kernel = constant(builder, &[input_channels, output_channels], weights);
        accumulator = if delay_rows == 0 {
            let projected = builder.matmul(input, &kernel);
            builder.add(&accumulator, &projected)
        } else {
            // The sliced source row r contributes to accumulator row r +
            // delay_rows. A whole-timestep shift preserves the example slot.
            let source = builder.slice(input, 0, 0, rows - delay_rows, 1);
            let projected = builder.matmul(&source, &kernel);
            let tail = builder.slice(&accumulator, 0, delay_rows, rows, 1);
            let sum = builder.add(&tail, &projected);
            let prefix = builder.slice(&accumulator, 0, 0, delay_rows, 1);
            builder.concat(&[&prefix, &sum], 0)
        };
    }
    accumulator
}

fn column_bytes(
    samples: &[f32],
    steps: u32,
    channels: u32,
    time: u32,
) -> impl Iterator<Item = u8> + '_ {
    let stride = (steps * channels) as usize;
    let start = (time * channels) as usize;
    let stop = start + channels as usize;
    samples.chunks_exact(stride).flat_map(move |row| {
        row[start..stop]
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
    })
}

fn validate_samples(
    batch: u32,
    steps: u32,
    input_channels: u32,
    samples: &[f32],
) -> Result<(), CausalConv1dError> {
    validate_input_shape(batch, steps, input_channels)?;
    if samples.len() != (batch * steps * input_channels) as usize {
        return Err(CausalConv1dError::InputLength);
    }
    if !samples.iter().all(in_range) {
        return Err(CausalConv1dError::InputValue);
    }
    Ok(())
}

fn validate_parameters(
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
