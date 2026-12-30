//! F32 MatrixIR adjoints for one fixed valid 5×5 spatial convolution.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, TensorId};
use std::fmt;

const MAX_BATCH: u32 = 16;
const IMAGE_SIDE: u32 = 5;
const KERNEL_SIDE: u32 = 2;
const FEATURE_SIDE: u32 = IMAGE_SIDE - KERNEL_SIDE + 1;
const CHANNELS: u32 = 2;
const IMAGE_VALUES: u32 = IMAGE_SIDE * IMAGE_SIDE;
const POSITIONS: u32 = FEATURE_SIDE * FEATURE_SIDE;
const OUTPUT_VALUES: u32 = POSITIONS * CHANNELS;
const TAPS: u32 = KERNEL_SIDE * KERNEL_SIDE;
const PATCH_VALUES: u32 = POSITIONS * TAPS;
const KERNEL_VALUES: u32 = TAPS * CHANNELS;
const MAX_MAGNITUDE: f32 = 32.0;

/// The graph and its ordered input and output bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conv2dAdjointsGraph {
    /// F32 MatrixIR graph with its owned packed kernel and patch selector.
    pub graph: Graph,
    /// Image input `[B,5,5,1]`, contiguous NHWC.
    pub image: TensorId,
    /// Output adjoint input `[B,4,4,2]`, contiguous NHWC.
    pub upstream: TensorId,
    /// Input adjoints `[B,5,5,1]`, contiguous NHWC.
    pub d_input: TensorId,
    /// Shared kernel adjoints `[2,2,1,2]`, contiguous KH/KW/Cin/Cout.
    pub d_kernel: TensorId,
    /// Shared bias adjoints `[2]`, in output channel order.
    pub d_bias: TensorId,
}

/// Invalid geometry, payload, or generated MatrixIR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conv2dAdjointsError {
    /// Batch must be between 1 and 16 inclusive.
    Batch,
    /// The kernel must have eight coefficients.
    KernelLength,
    /// A kernel coefficient is outside the admitted finite range.
    KernelValue,
    /// The image input length does not match its NHWC binding.
    ImageLength,
    /// An image value is outside the admitted finite range.
    ImageValue,
    /// The upstream length does not match its NHWC binding.
    UpstreamLength,
    /// An upstream value is outside the admitted finite range.
    UpstreamValue,
    /// MatrixIR refused the generated graph.
    Graph(IrError),
}

impl fmt::Display for Conv2dAdjointsError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "Conv2D adjoints {self:?}")
    }
}

impl std::error::Error for Conv2dAdjointsError {}

fn validate_batch(batch: u32) -> Result<(), Conv2dAdjointsError> {
    if (1..=MAX_BATCH).contains(&batch) {
        Ok(())
    } else {
        Err(Conv2dAdjointsError::Batch)
    }
}

fn admitted(values: &[f32]) -> bool {
    values
        .iter()
        .all(|value| (-MAX_MAGNITUDE..=MAX_MAGNITUDE).contains(value))
}

fn f32_le(values: &[f32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Check both dynamic NHWC rows and encode them in graph input order.
///
/// A caller directly providing bytes to an executor must enforce these
/// same shape and numerical constraints before dispatch.
pub fn encode_conv2d_adjoint_inputs(
    batch: u32,
    image: &[f32],
    upstream: &[f32],
) -> Result<[Vec<u8>; 2], Conv2dAdjointsError> {
    validate_batch(batch)?;
    if image.len() != (batch * IMAGE_VALUES) as usize {
        return Err(Conv2dAdjointsError::ImageLength);
    }
    if upstream.len() != (batch * OUTPUT_VALUES) as usize {
        return Err(Conv2dAdjointsError::UpstreamLength);
    }
    if !admitted(image) {
        return Err(Conv2dAdjointsError::ImageValue);
    }
    if !admitted(upstream) {
        return Err(Conv2dAdjointsError::UpstreamValue);
    }
    Ok([f32_le(image), f32_le(upstream)])
}

/// Lower the input, kernel and bias adjoints using the shared native
/// F32 op subset. The fixed spatial geometry uses only complete windows.
pub fn build_conv2d_adjoints_graph(
    batch: u32,
    kernel: &[f32],
) -> Result<Conv2dAdjointsGraph, Conv2dAdjointsError> {
    validate_batch(batch)?;
    if kernel.len() != KERNEL_VALUES as usize {
        return Err(Conv2dAdjointsError::KernelLength);
    }
    if !admitted(kernel) {
        return Err(Conv2dAdjointsError::KernelValue);
    }

    // The two matrices use the same image coordinate for each tap.
    // The dX matrix sends one upstream channel to its covered image pixel.
    // The selector gathers that pixel into a row of the patch matrix.
    let mut kernel_transpose = vec![0.0; (OUTPUT_VALUES * IMAGE_VALUES) as usize];
    let mut selector = vec![0.0; (IMAGE_VALUES * PATCH_VALUES) as usize];
    for position in 0..POSITIONS {
        let y = position / FEATURE_SIDE;
        let x = position % FEATURE_SIDE;
        for tap in 0..TAPS {
            let ky = tap / KERNEL_SIDE;
            let kx = tap % KERNEL_SIDE;
            let pixel = (y + ky) * IMAGE_SIDE + x + kx;
            let patch_column = position * TAPS + tap;
            selector[(pixel * PATCH_VALUES + patch_column) as usize] = 1.0;
            for channel in 0..CHANNELS {
                let gradient_column = position * CHANNELS + channel;
                kernel_transpose[(gradient_column * IMAGE_VALUES + pixel) as usize] =
                    kernel[(tap * CHANNELS + channel) as usize];
            }
        }
    }

    let image_shape = Shape::from(&[batch, IMAGE_SIDE, IMAGE_SIDE, 1]);
    let upstream_shape = Shape::from(&[batch, FEATURE_SIDE, FEATURE_SIDE, CHANNELS]);
    let mut builder = GraphBuilder::new();
    let image = builder.input(DType::F32, image_shape.clone());
    let upstream = builder.input(DType::F32, upstream_shape);
    let packed_kernel = builder.constant(
        DType::F32,
        Shape::from(&[OUTPUT_VALUES, IMAGE_VALUES]),
        f32_le(&kernel_transpose),
    );
    let patch_selector = builder.constant(
        DType::F32,
        Shape::from(&[IMAGE_VALUES, PATCH_VALUES]),
        f32_le(&selector),
    );

    let upstream_per_image = builder.reshape(&upstream, Shape::from(&[batch, OUTPUT_VALUES]));
    let d_input_flat = builder.matmul(&upstream_per_image, &packed_kernel);
    let d_input = builder.reshape(&d_input_flat, image_shape);

    let image_flat = builder.reshape(&image, Shape::from(&[batch, IMAGE_VALUES]));
    let images_with_patches = builder.matmul(&image_flat, &patch_selector);
    let positions = batch * POSITIONS;
    let patches = builder.reshape(&images_with_patches, Shape::from(&[positions, TAPS]));
    let patches_transposed = builder.transpose(&patches, vec![1, 0]);
    let upstream_per_patch = builder.reshape(&upstream, Shape::from(&[positions, CHANNELS]));
    let kernels = builder.matmul(&patches_transposed, &upstream_per_patch);
    let d_kernel = builder.reshape(
        &kernels,
        Shape::from(&[KERNEL_SIDE, KERNEL_SIDE, 1, CHANNELS]),
    );
    let d_bias = builder.reduce_sum(&upstream_per_patch, vec![0], false);

    builder.output(&d_input);
    builder.output(&d_kernel);
    builder.output(&d_bias);
    let graph = builder.build().map_err(Conv2dAdjointsError::Graph)?;
    Ok(Conv2dAdjointsGraph {
        graph,
        image: image.id,
        upstream: upstream.id,
        d_input: d_input.id,
        d_kernel: d_kernel.id,
        d_bias: d_bias.id,
    })
}
