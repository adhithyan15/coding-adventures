use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor};
use std::fmt;

const MAX_TAPS: u32 = 256;
const MAX_TENSOR_STORAGE_BYTES: u64 = 64 * 1024 * 1024;

/// A request that cannot be lowered to a valid Conv1D graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidConv1dError {
    /// The input must have shape `[batch, width]` with both dimensions positive.
    InvalidInputShape,
    /// The kernel must have 1–256 taps and fit in the input width.
    InvalidKernelLength,
    /// All kernel taps and the bias must be finite.
    NonFiniteParameter,
    /// The graph's logical tensor storage is greater than 64 MiB.
    TensorStorageLimit,
    /// MatrixIR rejected the graph.
    InvalidGraph(IrError),
}

impl fmt::Display for ValidConv1dError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInputShape => f.write_str("expected a positive [batch, width] shape"),
            Self::InvalidKernelLength => f.write_str("expected 1–256 taps within the input width"),
            Self::NonFiniteParameter => f.write_str("kernel and bias must be finite"),
            Self::TensorStorageLimit => {
                f.write_str("graph exceeds the 64 MiB tensor storage limit")
            }
            Self::InvalidGraph(error) => write!(f, "invalid Conv1D MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for ValidConv1dError {}

/// Lower a frozen single-channel, valid, stride-one Conv1D to MatrixIR.
///
/// The graph takes one row-major F32 tensor of shape `[batch, width]`.
/// Its sole output has shape `[batch, width - kernel.len() + 1]`.
/// Each output starts at positive zero, accumulates F32 products in tap
/// order, then adds `bias`. The kernel uses neural-network cross-correlation
/// order. Callers supply input values at runtime, using the executor's F32
/// semantics for overflow and nonfinite values.
///
/// The lowerer rejects malformed shapes, nonfinite parameters, more than 256
/// taps, and graphs requiring over 64 MiB of combined logical tensor storage.
/// Run the resulting graph on an executor that supports MatrixIR Slice.
pub fn build_valid_conv1d_graph(
    input_shape: &Shape,
    kernel: &[f32],
    bias: f32,
) -> Result<Graph, ValidConv1dError> {
    let &[batch, width] = input_shape.dims.as_slice() else {
        return Err(ValidConv1dError::InvalidInputShape);
    };
    if batch == 0 || width == 0 {
        return Err(ValidConv1dError::InvalidInputShape);
    }
    let taps = u32::try_from(kernel.len()).map_err(|_| ValidConv1dError::InvalidKernelLength)?;
    if !(1..=width.min(MAX_TAPS)).contains(&taps) {
        return Err(ValidConv1dError::InvalidKernelLength);
    }
    if !bias.is_finite() || kernel.iter().any(|tap| !tap.is_finite()) {
        return Err(ValidConv1dError::NonFiniteParameter);
    }

    let output_width = width - taps + 1;
    let input_elements = u64::from(batch) * u64::from(width);
    let output_elements = u64::from(batch) * u64::from(output_width);
    // Each tap needs a slice, expanded tap, product and sum. Three more
    // output-shaped tensors hold expanded zero, expanded bias and the result.
    // MatrixIR records both the literal and the Const output for each
    // one-element constant (zero, bias and each tap).
    let total_elements = output_elements
        .checked_mul(u64::from(4 * taps + 3))
        .and_then(|elements| elements.checked_add(input_elements))
        .and_then(|elements| elements.checked_add(u64::from(2 * (taps + 2))));
    if !total_elements
        .is_some_and(|count| count <= MAX_TENSOR_STORAGE_BYTES / DType::F32.size_bytes() as u64)
    {
        return Err(ValidConv1dError::TensorStorageLimit);
    }

    let output_shape = Shape::from(&[batch, output_width]);
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, input_shape.clone());
    let mut sum = broadcast_scalar(&mut builder, 0.0, &output_shape);
    for (offset, &tap) in (0..taps).zip(kernel) {
        let samples = builder.slice(&input, 1, offset, offset + output_width, 1);
        let weight = broadcast_scalar(&mut builder, tap, &output_shape);
        let product = builder.mul(&samples, &weight);
        sum = builder.add(&sum, &product);
    }
    let bias = broadcast_scalar(&mut builder, bias, &output_shape);
    let output = builder.add(&sum, &bias);
    builder.output(&output);
    builder.build().map_err(ValidConv1dError::InvalidGraph)
}

fn broadcast_scalar(builder: &mut GraphBuilder, value: f32, shape: &Shape) -> Tensor {
    let literal = builder.constant(
        DType::F32,
        Shape::from(&[1, 1]),
        value.to_le_bytes().to_vec(),
    );
    builder.broadcast(&literal, shape.clone())
}
