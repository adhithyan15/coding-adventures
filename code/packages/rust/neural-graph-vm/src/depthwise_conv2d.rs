//! Bounded, valid depthwise F32 convolution lowered to ordinary MatrixIR.

use matrix_ir::{Constant, DType, Graph, GraphBuilder, IrError, Op, Shape, Tensor};
use std::{fmt, mem::size_of};

/// Limits supplied by the caller or the exact counts of an admitted graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DepthwiseConv2dResources {
    /// Number of MatrixIR ops, including Const.
    pub ops: u64,
    /// Sum of F32 byte extents for every tensor descriptor in the graph.
    pub logical_tensor_bytes: u64,
    /// Number of elementwise products from applying the depthwise weights.
    pub products: u64,
}

impl Default for DepthwiseConv2dResources {
    fn default() -> Self {
        Self {
            ops: 65_536,
            logical_tensor_bytes: 256 * 1024 * 1024,
            products: 32 * 1024 * 1024,
        }
    }
}

/// Three resources counted before the graph is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepthwiseConv2dResource {
    Ops,
    LogicalTensorBytes,
    Products,
}

/// A single-input, single-output NHWC graph and its exact resource counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepthwiseConv2dGraph {
    pub graph: Graph,
    pub resources: DepthwiseConv2dResources,
}

/// Refusals from shape and coefficient validation, admission, or MatrixIR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DepthwiseConv2dError {
    InvalidGeometry {
        input_nhwc: [u32; 4],
        kernel_hw: [u32; 2],
        stride_hw: [u32; 2],
    },
    ArithmeticOverflow(DepthwiseConv2dResource),
    LimitExceeded {
        resource: DepthwiseConv2dResource,
        required: u64,
        limit: u64,
    },
    RepresentationLimit {
        ops: u64,
        tensors: u64,
        input_bytes: u64,
    },
    WeightLength {
        expected: u64,
        actual: usize,
    },
    BiasLength {
        expected: u64,
        actual: usize,
    },
    NonfiniteWeight {
        index: usize,
    },
    NonfiniteBias {
        index: usize,
    },
    InvalidGraph(IrError),
}

impl fmt::Display for DepthwiseConv2dError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidGeometry { input_nhwc, kernel_hw, stride_hw } => write!(
                f, "invalid Conv2D geometry for input {input_nhwc:?}, kernel {kernel_hw:?}, stride {stride_hw:?}"
            ),
            Self::ArithmeticOverflow(resource) => write!(f, "Conv2D {resource:?} count overflows u64"),
            Self::LimitExceeded { resource, required, limit } => write!(
                f, "Conv2D {resource:?} requires {required}, exceeding limit {limit}"
            ),
            Self::RepresentationLimit { ops, tensors, input_bytes } => write!(
                f, "Conv2D cannot represent {ops} ops, {tensors} tensors and a {input_bytes}-byte input"
            ),
            Self::WeightLength { expected, actual } => write!(f, "Conv2D expects {expected} weights, got {actual}"),
            Self::BiasLength { expected, actual } => write!(f, "Conv2D expects {expected} bias values, got {actual}"),
            Self::NonfiniteWeight { index } => write!(f, "Conv2D weight {index} must be finite"),
            Self::NonfiniteBias { index } => write!(f, "Conv2D bias {index} must be finite"),
            Self::InvalidGraph(error) => write!(f, "invalid depthwise Conv2D MatrixIR graph: {error:?}"),
        }
    }
}

impl std::error::Error for DepthwiseConv2dError {}

struct Layout {
    output: Shape,
    channel: Shape,
    height_span: u32,
    width_span: u32,
    taps: u64,
    resources: DepthwiseConv2dResources,
}

impl Layout {
    fn admit(
        input: [u32; 4],
        kernel: [u32; 2],
        stride: [u32; 2],
        limits: DepthwiseConv2dResources,
    ) -> Result<Self, DepthwiseConv2dError> {
        use DepthwiseConv2dError::{
            ArithmeticOverflow, InvalidGeometry, LimitExceeded, RepresentationLimit,
        };
        use DepthwiseConv2dResource::{LogicalTensorBytes, Ops, Products};

        let [batch, height, width, channels] = input;
        let [kh, kw] = kernel;
        let [sh, sw] = stride;
        if input.contains(&0)
            || kernel.contains(&0)
            || stride.contains(&0)
            || kh > height
            || kw > width
        {
            return Err(InvalidGeometry {
                input_nhwc: input,
                kernel_hw: kernel,
                stride_hw: stride,
            });
        }
        let out_height = (height - kh) / sh + 1;
        let out_width = (width - kw) / sw + 1;
        let output = Shape::from(&[batch, out_height, out_width, channels]);
        let channel = Shape::from(&[1, 1, 1, channels]);
        let taps = u64::from(kh) * u64::from(kw);
        let ops = taps
            .checked_mul(5)
            .and_then(|tap_ops| tap_ops.checked_add(u64::from(kh) + 5))
            .ok_or(ArithmeticOverflow(Ops))?;
        let bytes = |shape: &Shape| {
            shape
                .byte_size(DType::F32)
                .ok_or(ArithmeticOverflow(LogicalTensorBytes))
        };
        let input_bytes = bytes(&Shape::from(&input))?;
        let height_slice_bytes = bytes(&Shape::from(&[batch, out_height, width, channels]))?;
        let output_bytes = bytes(&output)?;
        let channel_bytes = bytes(&channel)?;
        let products = taps
            .checked_mul(output.numel().ok_or(ArithmeticOverflow(Products))?)
            .ok_or(ArithmeticOverflow(Products))?;

        // Const has a literal tensor and a result tensor. Each tap also
        // makes four output-shaped tensors, and setup/finishing makes three.
        let mut logical_tensor_bytes = input_bytes;
        for (count, extent) in [
            (u64::from(kh), height_slice_bytes),
            (4 * taps + 3, output_bytes),
            (2 * (taps + 1), channel_bytes),
            (2, DType::F32.size_bytes() as u64),
        ] {
            logical_tensor_bytes = count
                .checked_mul(extent)
                .and_then(|group_bytes| logical_tensor_bytes.checked_add(group_bytes))
                .ok_or(ArithmeticOverflow(LogicalTensorBytes))?;
        }
        for (resource, required, limit) in [
            (Ops, ops, limits.ops),
            (
                LogicalTensorBytes,
                logical_tensor_bytes,
                limits.logical_tensor_bytes,
            ),
            (Products, products, limits.products),
        ] {
            if required > limit {
                return Err(LimitExceeded {
                    resource,
                    required,
                    limit,
                });
            }
        }
        let tensors = ops.checked_add(taps + 3).ok_or(ArithmeticOverflow(Ops))?;
        let native_extent = isize::MAX as u64;
        if tensors > u64::from(u32::MAX) + 1
            || tensors > native_extent / size_of::<Tensor>() as u64
            || ops > native_extent / size_of::<Op>() as u64
            || taps + 2 > native_extent / size_of::<Constant>() as u64
            || input_bytes > native_extent
        {
            return Err(RepresentationLimit {
                ops,
                tensors,
                input_bytes,
            });
        }

        Ok(Self {
            output,
            channel,
            // By construction (O - 1) * stride <= D - K. Adding a tap
            // offset in 0..K to this span also fits the input extent D.
            height_span: (out_height - 1) * sh + 1,
            width_span: (out_width - 1) * sw + 1,
            taps,
            resources: DepthwiseConv2dResources {
                ops,
                logical_tensor_bytes,
                products,
            },
        })
    }
}

/// Lower depth-multiplier-one valid convolution with positive strides.
/// `weights` and `bias` have shapes `[KH,KW,C]` and `[C]`. They must be
/// finite and are encoded as little-endian F32 constants. The sole input
/// has shape `[N,H,W,C]`. Separate F32 products and additions accumulate
/// from positive zero in tap row-major order, then add the bias. The
/// executor defines F32 behavior for input words and overflow.
pub fn build_depthwise_conv2d(
    input_nhwc: [u32; 4],
    kernel_hw: [u32; 2],
    stride_hw: [u32; 2],
    weights: &[f32],
    bias: &[f32],
    limits: DepthwiseConv2dResources,
) -> Result<DepthwiseConv2dGraph, DepthwiseConv2dError> {
    use DepthwiseConv2dError::{
        BiasLength, InvalidGraph, NonfiniteBias, NonfiniteWeight, WeightLength,
    };

    let layout = Layout::admit(input_nhwc, kernel_hw, stride_hw, limits)?;
    let channels = u64::from(input_nhwc[3]);
    // Output has at least one position per channel, so the admitted product
    // count already bounds taps * channels.
    let weight_total = layout.taps * channels;
    if weights.len() as u64 != weight_total {
        return Err(WeightLength {
            expected: weight_total,
            actual: weights.len(),
        });
    }
    if bias.len() as u64 != channels {
        return Err(BiasLength {
            expected: channels,
            actual: bias.len(),
        });
    }
    if let Some(index) = weights.iter().position(|value| !value.is_finite()) {
        return Err(NonfiniteWeight { index });
    }
    if let Some(index) = bias.iter().position(|value| !value.is_finite()) {
        return Err(NonfiniteBias { index });
    }

    let [kh, kw] = kernel_hw;
    let [sh, sw] = stride_hw;
    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, Shape::from(&input_nhwc));
    let zero = builder.constant(
        DType::F32,
        Shape::from(&[1; 4]),
        0.0f32.to_le_bytes().to_vec(),
    );
    let mut accumulator = builder.broadcast(&zero, layout.output.clone());
    let mut tap_weights = weights.chunks_exact(channels as usize);
    for ky in 0..kh {
        let row = builder.slice(&input, 1, ky, ky + layout.height_span, sh);
        for kx in 0..kw {
            let position = builder.slice(&row, 2, kx, kx + layout.width_span, sw);
            let values = tap_weights.next().expect("coefficient length checked");
            let weights = broadcast_channels(&mut builder, &layout, values);
            let product = builder.mul(&position, &weights);
            accumulator = builder.add(&accumulator, &product);
        }
    }
    let bias = broadcast_channels(&mut builder, &layout, bias);
    let output = builder.add(&accumulator, &bias);
    builder.output(&output);
    Ok(DepthwiseConv2dGraph {
        graph: builder.build().map_err(InvalidGraph)?,
        resources: layout.resources,
    })
}

fn broadcast_channels(builder: &mut GraphBuilder, layout: &Layout, values: &[f32]) -> Tensor {
    let literal = builder.constant(
        DType::F32,
        layout.channel.clone(),
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
    );
    builder.broadcast(&literal, layout.output.clone())
}
