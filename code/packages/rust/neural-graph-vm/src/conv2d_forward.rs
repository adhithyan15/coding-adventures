//! Frozen valid NHWC spatial convolution using one native F32 MatMul.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 256;
const MAX_IMAGE_SIDE: u32 = 16;
const MAX_KERNEL_SIDE: u32 = 5;
const MAX_CHANNELS: u32 = 8;
const MAX_VALUE: f32 = 32.0;
const MAX_STORAGE_WORDS: u64 = 2 * 1024 * 1024;
const MAX_MULTIPLY_ADD_TERMS: u64 = 32 * 1024 * 1024;

/// Fixed NHWC image and valid convolution geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conv2dShape {
    /// Number of independent images, 1–256.
    pub batch: u32,
    /// Image rows, 1–16.
    pub input_height: u32,
    /// Image columns, 1–16.
    pub input_width: u32,
    /// Input feature channels, 1–8.
    pub input_channels: u32,
    /// Kernel rows, 1–5 and at most the image height.
    pub kernel_height: u32,
    /// Kernel columns, 1–5 and at most the image width.
    pub kernel_width: u32,
    /// Output feature channels, 1–8.
    pub output_channels: u32,
    /// Vertical step in pixels, 1 or 2.
    pub stride_height: u32,
    /// Horizontal step in pixels, 1 or 2.
    pub stride_width: u32,
}

/// Validated frozen graph and its NHWC tensor bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conv2dGraph {
    /// Graph with owned packed weights and bias.
    pub graph: Graph,
    /// The F32 image input in row-major NHWC order.
    pub input: TensorId,
    /// The F32 feature map in row-major NHWC order.
    pub output: TensorId,
}

/// A rejected convolution shape, payload, or graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conv2dError {
    /// A dimension or stride is outside the valid shape contract.
    InvalidShape,
    /// Kernel or bias length disagrees with the shape.
    ParameterLength,
    /// A coefficient is nonfinite or has magnitude greater than 32.
    ParameterValue,
    /// The image payload has the wrong number of features.
    InputLength,
    /// An image feature is nonfinite or has magnitude greater than 32.
    InputValue,
    /// The graph would exceed 8 MiB of logical tensor storage.
    StorageLimit,
    /// The graph would exceed 32 Mi dense multiply-add terms.
    WorkLimit,
    /// MatrixIR rejected the generated graph.
    InvalidGraph(IrError),
}

impl fmt::Display for Conv2dError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidShape => {
                f.write_str("invalid Conv2D shape or stride for bounded valid convolution")
            }
            Self::ParameterLength => {
                f.write_str("kernel and bias lengths must match the Conv2D shape")
            }
            Self::ParameterValue => {
                f.write_str("Conv2D parameters must be finite and in [-32, 32]")
            }
            Self::InputLength => f.write_str("Conv2D input length must match the NHWC shape"),
            Self::InputValue => f.write_str("Conv2D inputs must be finite and in [-32, 32]"),
            Self::StorageLimit => f.write_str("Conv2D exceeds 8 MiB of logical tensor storage"),
            Self::WorkLimit => f.write_str("Conv2D exceeds 32 Mi dense multiply-add terms"),
            Self::InvalidGraph(error) => write!(f, "invalid Conv2D MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for Conv2dError {}

struct Layout {
    output_height: u32,
    output_width: u32,
    input_features: u32,
    output_features: u32,
}

impl Conv2dShape {
    fn layout(self) -> Result<Layout, Conv2dError> {
        let Self {
            batch,
            input_height,
            input_width,
            input_channels,
            kernel_height,
            kernel_width,
            output_channels,
            stride_height,
            stride_width,
        } = self;
        if !(1..=MAX_BATCH).contains(&batch)
            || !(1..=MAX_IMAGE_SIDE).contains(&input_height)
            || !(1..=MAX_IMAGE_SIDE).contains(&input_width)
            || !(1..=MAX_KERNEL_SIDE.min(input_height)).contains(&kernel_height)
            || !(1..=MAX_KERNEL_SIDE.min(input_width)).contains(&kernel_width)
            || !(1..=MAX_CHANNELS).contains(&input_channels)
            || !(1..=MAX_CHANNELS).contains(&output_channels)
            || !(1..=2).contains(&stride_height)
            || !(1..=2).contains(&stride_width)
        {
            return Err(Conv2dError::InvalidShape);
        }

        let output_height = 1 + (input_height - kernel_height) / stride_height;
        let output_width = 1 + (input_width - kernel_width) / stride_width;
        let input_features = input_height * input_width * input_channels;
        let output_features = output_height * output_width * output_channels;
        let (b, input, output) = (
            u64::from(batch),
            u64::from(input_features),
            u64::from(output_features),
        );
        // Count both the image and its flattening, four result-sized
        // tensors, and the literal and materialized forms of each constant.
        let words =
            2 * b * input + 4 * b * output + 2 * input * output + 2 * u64::from(output_channels);
        if words > MAX_STORAGE_WORDS {
            return Err(Conv2dError::StorageLimit);
        }
        if b * input * output > MAX_MULTIPLY_ADD_TERMS {
            return Err(Conv2dError::WorkLimit);
        }
        Ok(Layout {
            output_height,
            output_width,
            input_features,
            output_features,
        })
    }
}

/// Validate shape, exact feature count, and finite values before encoding.
///
/// Raw graph consumers must enforce the same NHWC and numeric contract.
pub fn encode_conv2d_input(shape: Conv2dShape, features: &[f32]) -> Result<Vec<u8>, Conv2dError> {
    let layout = shape.layout()?;
    if features.len() != (shape.batch * layout.input_features) as usize {
        return Err(Conv2dError::InputLength);
    }
    if !in_range(features.iter()) {
        return Err(Conv2dError::InputValue);
    }
    Ok(f32_bytes(features))
}

fn in_range<'a>(values: impl IntoIterator<Item = &'a f32>) -> bool {
    values
        .into_iter()
        .all(|value| (-MAX_VALUE..=MAX_VALUE).contains(value))
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Build one frozen valid convolution with supplied row-major taps and bias.
///
/// Taps use `[kernel_height, kernel_width, input_channels, output_channels]`
/// order. Input and output use NHWC. This is a dense packed lowering for
/// small images, with a work limit that includes the packed zeroes.
///
/// ```
/// use neural_graph_vm::conv2d_forward::{build_valid_conv2d_graph, Conv2dShape};
/// let shape = Conv2dShape {
///     batch: 1, input_height: 5, input_width: 5, input_channels: 1,
///     kernel_height: 2, kernel_width: 2, output_channels: 2,
///     stride_height: 1, stride_width: 1,
/// };
/// let lowered = build_valid_conv2d_graph(shape, &[0.25; 8], &[0.0; 2]).unwrap();
/// assert_eq!(lowered.graph.outputs, [lowered.output]);
/// ```
pub fn build_valid_conv2d_graph(
    shape: Conv2dShape,
    kernel: &[f32],
    bias: &[f32],
) -> Result<Conv2dGraph, Conv2dError> {
    let layout = shape.layout()?;
    let Conv2dShape {
        batch,
        input_height,
        input_width,
        input_channels,
        kernel_height,
        kernel_width,
        output_channels,
        ..
    } = shape;
    if kernel.len() != (kernel_height * kernel_width * input_channels * output_channels) as usize
        || bias.len() != output_channels as usize
    {
        return Err(Conv2dError::ParameterLength);
    }
    if !in_range(kernel.iter().chain(bias)) {
        return Err(Conv2dError::ParameterValue);
    }

    let mut builder = GraphBuilder::new();
    let input = builder.input(
        DType::F32,
        Shape::from(&[batch, input_height, input_width, input_channels]),
    );
    let flattened = builder.reshape(&input, Shape::from(&[batch, layout.input_features]));
    let weights = builder.constant(
        DType::F32,
        Shape::from(&[layout.input_features, layout.output_features]),
        packed_weights(shape, &layout, kernel),
    );
    let feature_map = builder.matmul(&flattened, &weights);
    let output_shape = Shape::from(&[
        batch,
        layout.output_height,
        layout.output_width,
        output_channels,
    ]);
    let feature_map = builder.reshape(&feature_map, output_shape.clone());
    let bias = builder.constant(
        DType::F32,
        Shape::from(&[1, 1, 1, output_channels]),
        f32_bytes(bias),
    );
    let bias = builder.broadcast(&bias, output_shape);
    let output = builder.add(&feature_map, &bias);
    builder.output(&output);
    Ok(Conv2dGraph {
        graph: builder.build().map_err(Conv2dError::InvalidGraph)?,
        input: input.id,
        output: output.id,
    })
}

fn packed_weights(shape: Conv2dShape, layout: &Layout, kernel: &[f32]) -> Vec<u8> {
    let kernel = f32_bytes(kernel);
    let channel_bytes = (shape.output_channels * 4) as usize;
    let mut packed = vec![0; (layout.input_features * layout.output_features * 4) as usize];
    for y in 0..layout.output_height {
        for x in 0..layout.output_width {
            let position = y * layout.output_width + x;
            for dy in 0..shape.kernel_height {
                for dx in 0..shape.kernel_width {
                    let input_y = y * shape.stride_height + dy;
                    let input_x = x * shape.stride_width + dx;
                    let pixel = input_y * shape.input_width + input_x;
                    for ci in 0..shape.input_channels {
                        // The packed row selects one HWC feature. The column
                        // block carries all output channels at one position.
                        let row = pixel * shape.input_channels + ci;
                        let tap = (dy * shape.kernel_width + dx) * shape.input_channels + ci;
                        let from = tap as usize * channel_bytes;
                        let to = (row * layout.output_features * 4) as usize
                            + position as usize * channel_bytes;
                        packed[to..to + channel_bytes]
                            .copy_from_slice(&kernel[from..from + channel_bytes]);
                    }
                }
            }
        }
    }
    packed
}
