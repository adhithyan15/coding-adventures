//! Forward lowering for a small, frozen one-channel motif CNN.

use matrix_ir::{DType, Graph, GraphBuilder, IrError, Shape, Tensor};
use std::fmt;

const MAX_DIMENSION: u32 = 65_535;
const MAX_TAPS: u32 = 64;
const MAX_FILTERS: usize = 4;
const MAX_TENSOR_ELEMENTS: u128 = 4 * 1024 * 1024;
const MAX_TOTAL_ELEMENTS: u128 = 16 * 1024 * 1024;
const MAX_MATMUL_TERMS: u128 = 1 << 28;

/// Preprocessing applied separately to each input row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowPreprocessing {
    /// Apply the filters directly to the supplied samples.
    None,
    /// Subtract the mean of each complete row.
    Center,
}

/// One frozen filter and its corresponding scalar head weight.
#[derive(Clone, Copy, Debug)]
pub struct MotifFilter<'a> {
    /// Ordered cross-correlation taps, left to right.
    pub taps: &'a [f32],
    /// Added before pooling.
    pub bias: f32,
    /// Applied to this filter's pooled and activated response.
    pub head_weight: f32,
}

/// A motif CNN request that cannot be lowered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MotifCnnError {
    /// The input requires two positive, bounded dimensions.
    InvalidInputShape,
    /// There must be 1–4 filters of equal positive width within the input.
    InvalidKernels,
    /// Every tap, bias, and readout weight must be finite.
    NonFiniteParameters,
    /// A tensor or the combined logical storage exceeds the byte budget.
    TensorStorageLimit,
    /// The two MatMuls exceed the multiply-accumulate budget.
    WorkLimit,
    /// The generated graph failed MatrixIR validation.
    InvalidGraph(IrError),
}

impl fmt::Display for MotifCnnError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInputShape => output.write_str("expected a bounded [batch, width] shape"),
            Self::InvalidKernels => {
                output.write_str("expected 1–4 equal-width kernels of 1–64 taps within the input")
            }
            Self::NonFiniteParameters => {
                output.write_str("all motif CNN parameters must be finite")
            }
            Self::TensorStorageLimit => {
                output.write_str("motif CNN exceeds its tensor storage budget")
            }
            Self::WorkLimit => output.write_str("motif CNN exceeds its MatMul work budget"),
            Self::InvalidGraph(error) => {
                write!(output, "invalid motif CNN MatrixIR graph: {error:?}")
            }
        }
    }
}

impl std::error::Error for MotifCnnError {}

/// Build a MatrixIR graph from a bounded, frozen motif CNN.
///
/// The single F32 input uses row-major `[batch, width]` layout. The graph
/// has one `[batch, 1]` output after valid stride-one filtering, global
/// max pooling, tanh, and a sigmoid binary readout. Supply finite runtime
/// samples that keep intermediates finite. MatrixIR evaluates zero
/// coefficients outside each window too, and the executor supplies its
/// platform's F32 accumulation and activation rounding.
pub fn build_motif_cnn_graph(
    input_shape: &Shape,
    filters: &[MotifFilter<'_>],
    head_bias: f32,
    preprocessing: RowPreprocessing,
) -> Result<Graph, MotifCnnError> {
    let &[batch, width] = input_shape.dims.as_slice() else {
        return Err(MotifCnnError::InvalidInputShape);
    };
    if !(1..=MAX_DIMENSION).contains(&batch) || !(1..=MAX_DIMENSION).contains(&width) {
        return Err(MotifCnnError::InvalidInputShape);
    }
    let Some(first) = filters.first() else {
        return Err(MotifCnnError::InvalidKernels);
    };
    let taps = u32::try_from(first.taps.len()).map_err(|_| MotifCnnError::InvalidKernels)?;
    if filters.len() > MAX_FILTERS
        || !(1..=width.min(MAX_TAPS)).contains(&taps)
        || filters
            .iter()
            .any(|filter| filter.taps.len() != first.taps.len())
    {
        return Err(MotifCnnError::InvalidKernels);
    }
    if !head_bias.is_finite()
        || filters.iter().any(|filter| {
            !filter.bias.is_finite()
                || !filter.head_weight.is_finite()
                || filter.taps.iter().any(|tap| !tap.is_finite())
        })
    {
        return Err(MotifCnnError::NonFiniteParameters);
    }

    let filter_count = filters.len() as u32;
    let positions = width - taps + 1;
    let columns = filter_count * positions;
    check_resources(batch, width, filter_count, columns, preprocessing)?;

    let mut builder = GraphBuilder::new();
    let input = builder.input(DType::F32, input_shape.clone());
    let signal = match preprocessing {
        RowPreprocessing::None => input,
        RowPreprocessing::Center => {
            let mean = builder.reduce_mean(&input, vec![1], true);
            let mean = builder.broadcast(&mean, input_shape.clone());
            builder.sub(&input, &mean)
        }
    };

    // One column per (filter, position). The resource preflight bounds
    // the allocation and its indexing products before allocating bytes.
    let element_bytes = DType::F32.size_bytes();
    let mut band = vec![0; width as usize * columns as usize * element_bytes];
    for (filter_index, filter) in filters.iter().enumerate() {
        for position in 0..positions as usize {
            let column = filter_index * positions as usize + position;
            for (tap_index, tap) in filter.taps.iter().enumerate() {
                let row = position + tap_index;
                let start = (row * columns as usize + column) * element_bytes;
                band[start..start + element_bytes].copy_from_slice(&tap.to_le_bytes());
            }
        }
    }
    let band = builder.constant(DType::F32, Shape::from(&[width, columns]), band);
    let responses = builder.matmul(&signal, &band);
    let conv_bias = constant(
        &mut builder,
        &[1, columns],
        filters
            .iter()
            .flat_map(|filter| std::iter::repeat_n(filter.bias, positions as usize)),
    );
    let conv_bias = builder.broadcast(&conv_bias, Shape::from(&[batch, columns]));
    let responses = builder.add(&responses, &conv_bias);
    let responses = builder.reshape(&responses, Shape::from(&[batch, filter_count, positions]));
    let pooled = builder.reduce_max(&responses, vec![2], false);
    let activated = builder.tanh(&pooled);

    let head = constant(
        &mut builder,
        &[filter_count, 1],
        filters.iter().map(|filter| filter.head_weight),
    );
    let score_shape = Shape::from(&[batch, 1]);
    let head = builder.matmul(&activated, &head);
    let head_bias = broadcast_scalar(&mut builder, &score_shape, head_bias);
    let logit = builder.add(&head, &head_bias);

    // Both exponent arguments are nonpositive, including for logits
    // in the tails where exp(-logit) could overflow.
    let zero = broadcast_scalar(&mut builder, &score_shape, 0.0);
    let numerator = builder.min(&logit, &zero);
    let numerator = builder.exp(&numerator);
    let magnitude = builder.abs(&logit);
    let negative_magnitude = builder.neg(&magnitude);
    let denominator_tail = builder.exp(&negative_magnitude);
    let one = broadcast_scalar(&mut builder, &score_shape, 1.0);
    let denominator = builder.add(&one, &denominator_tail);
    let inverse = builder.recip(&denominator);
    let probability = builder.mul(&numerator, &inverse);
    builder.output(&probability);
    builder.build().map_err(MotifCnnError::InvalidGraph)
}

fn check_resources(
    batch: u32,
    width: u32,
    filters: u32,
    columns: u32,
    preprocessing: RowPreprocessing,
) -> Result<(), MotifCnnError> {
    let [batch, width, filters, columns] = [batch, width, filters, columns].map(u128::from);
    let input = batch * width;
    let coefficients = width * columns;
    let flat_responses = batch * columns;
    let pooled = batch * filters;
    if [input, coefficients, flat_responses, pooled]
        .into_iter()
        .any(|elements| elements > MAX_TENSOR_ELEMENTS)
    {
        return Err(MotifCnnError::TensorStorageLimit);
    }

    // Count all graph tensors, including the literal and materialized
    // tensor for every constant and both sides of the reshape.
    let constants = 2 * (coefficients + columns + filters + 3);
    let mut stored = input + 4 * flat_responses + 2 * pooled + 13 * batch + constants;
    if preprocessing == RowPreprocessing::Center {
        stored += 2 * input + batch;
    }
    if stored > MAX_TOTAL_ELEMENTS {
        return Err(MotifCnnError::TensorStorageLimit);
    }
    if batch * coefficients + pooled > MAX_MATMUL_TERMS {
        return Err(MotifCnnError::WorkLimit);
    }
    Ok(())
}

fn constant(
    builder: &mut GraphBuilder,
    dimensions: &[u32],
    values: impl IntoIterator<Item = f32>,
) -> Tensor {
    let bytes = values.into_iter().flat_map(f32::to_le_bytes).collect();
    builder.constant(DType::F32, Shape::from(dimensions), bytes)
}

fn broadcast_scalar(builder: &mut GraphBuilder, shape: &Shape, value: f32) -> Tensor {
    let scalar = constant(builder, &[1, 1], [value]);
    builder.broadcast(&scalar, shape.clone())
}
